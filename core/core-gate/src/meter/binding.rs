//! A call index follows the normal frozen call id through asks and waits. The
//! effect record also names the exact intent, so a retry cannot add a second send.
use super::*;
use core_rows::store::Want;

pub(super) fn drafts(batch: &Batch) -> impl Iterator<Item = &Draft> {
    batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) => Some(d),
        _ => None,
    })
}
pub(super) fn held_in(batch: &Batch) -> Result<HoldRow, Refusal> {
    let draft = drafts(batch)
        .find(|d| d.kind == core_line::KIND_HOLD)
        .ok_or_else(unavailable)?;
    core_rows::form::decode(&draft.body).map_err(|_| unavailable())
}

pub(super) fn claim(view: &dyn View, meter: &Meter, k: RowKey) -> Result<Batch, Refusal> {
    let expected = if let Some(old) = view.get(&k) {
        let (previous, _) = load(view, old.read().ok_or_else(unavailable)?)?;
        if !matches!(previous.closed, Some((End::NotSent { .. }, _))) {
            return Err(conflict());
        }
        Expected::Version(old.version())
    } else {
        Expected::Absent
    };
    Ok(Batch::new().expect(k.clone(), expected).put(meter.link(k)))
}

pub(crate) fn metered_hold(view: &dyn View, h: &HoldId) -> bool {
    view.get(&key(b'h', h.0)).is_some()
}

/// True when `call` is linked to a metered reservation or quote hold in `view`.
pub(crate) fn has_entry(view: &dyn View, call: CallId) -> bool {
    view.get(&key(b'c', call.0)).is_some()
        || view.get(&quote_hold_key(&judge::held_of(call))).is_some()
}

pub(crate) fn at_entry(gate: Option<&Gate>, view: &dyn View, call: CallId) -> Result<(), Refusal> {
    if let Some(effect) = pointer(view, &key(b'c', call.0))?
        && gate.and_then(|g| g.metered) != Some(effect)
    {
        return Err(conflict());
    }
    if view.get(&quote_hold_key(&judge::held_of(call))).is_some()
        && gate.and_then(|g| g.quoted_call.as_ref()).map(|a| a.call) != Some(call)
    {
        return Err(conflict());
    }
    Ok(())
}

pub(crate) fn continuation(gate: &Gate, f: &call::Flight) -> Result<Option<Id>, Refusal> {
    let view = gate.store.snapshot();
    let linked = pointer(&view, &key(b'c', f.call.0))?;
    let Some(effect) = gate.metered.or(linked) else {
        return Ok(None);
    };
    let (m, _) = load(&view, effect)?;
    if m.terminal().is_some() || (f.call == m.call && m.request != f.request) {
        return Err(conflict());
    }
    Ok(Some(effect))
}

/// The reservation this act goes on under was given back unused: the act may only end.
pub(crate) fn given_back(gate: &Gate, call: CallId) -> bool {
    let view = gate.store.snapshot();
    let Ok(Some(effect)) = pointer(&view, &key(b'c', call.0)) else {
        return false;
    };
    load(&view, effect).is_ok_and(|(m, _)| m.went_back())
}

pub(crate) fn attach(
    gate: &Gate,
    view: &dyn View,
    effect: Id,
    j: &judge::Judged,
) -> Result<HoldId, Refusal> {
    let (m, _) = load(view, effect)?;
    m.live(gate, view, j.times.authority)?;
    limits::authorize(gate, view, &m.quote, j)?;
    Ok(m.admission.lease.hold)
}

fn verb_priced(gate: &Gate, verb: &Name) -> bool {
    gate.tables
        .verbs
        .get(verb)
        .is_some_and(|v| v.decl.money.is_some() || v.decl.can_make_money_leave())
}

fn port_metered(gate: &Gate, row: &IntentRow) -> bool {
    gate.ports
        .outside
        .get(&row.port)
        .is_some_and(|p| p.meters_operation(row.operation.as_ref()))
}

/// True when `row` is priced, metered by its host port, or classified as a paid request.
pub(crate) fn is_egress_guarded(gate: &Gate, view: &dyn View, row: &IntentRow) -> bool {
    row.hold.is_some()
        || verb_priced(gate, &row.verb)
        || port_metered(gate, row)
        || effect::broker::is_paid_intent(gate, view, row)
}

#[cfg(test)]
pub(crate) fn before_send(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    times: Times,
) -> Result<(), Refusal> {
    before_send_checked(gate, view, row, times).map_err(|(r, _)| r)
}

#[allow(clippy::result_large_err)]
pub(crate) fn before_send_checked(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    times: Times,
) -> Result<(), (Refusal, Option<EgressDecision>)> {
    limits::still_authorized(gate, &row.under, times.authority).map_err(|r| (r, None))?;
    let priced = verb_priced(gate, &row.verb);
    let metered = port_metered(gate, row);
    let paid_frame = effect::broker::is_paid_intent(gate, view, row);
    let Some(hold) = row.hold else {
        if paid_frame {
            return Err((
                Refusal::new(
                    core_secret::words::PAID_WITHOUT_HOLD,
                    "a paid use needs a hold on its line (LN-4)",
                ),
                None,
            ));
        }
        if priced || metered {
            return Err((unavailable(), None));
        }
        return Ok(());
    };
    crate::switch::dispatches(gate, view, Some(hold), times.authority).map_err(|r| (r, None))?;
    if let Some(effect) = pointer(view, &key(b'h', hold.0)).map_err(|r| (r, None))? {
        let (m, _) = load(view, effect).map_err(|r| (r, None))?;
        if named::exists(view, effect)
            || m.admission.lease.hold != hold
            || m.intent != Some(row.key)
            || row.tries != 1
            || row.place != m.place
            || row.for_whom.person_id() != Some(m.quote.person)
            || (m.auto_settle && (effect != row.key.sent_under() || m.quote.effect != effect))
        {
            return Err((conflict(), None));
        }
        if m.auto_settle {
            return verify_awaited_dispatch(gate, row, &m, times);
        }
        return m.live(gate, view, times.authority).map_err(|r| (r, None));
    }
    if metered {
        return Err((unavailable(), None));
    }
    let hold_row = core_line::read_hold_row(view, &hold).ok_or_else(|| (unavailable(), None))?;
    if hold_row.stage != HoldStage::Held || hold_row.amount == 0 {
        return Err((conflict(), None));
    }
    let matches_act = match hold_row.held_for {
        HeldFor::Act(act) => act == row.key.call.0,
        HeldFor::Try { work, .. } => work == row.work.0,
    };
    if !matches_act {
        return Err((conflict(), None));
    }
    let line = core_line::read_line(view, &hold_row.line).ok_or_else(|| (unavailable(), None))?;
    if line.generation != hold_row.generation || line.payer != hold_row.payer {
        return Err((unavailable(), None));
    }
    if let Some(money) = gate
        .tables
        .verbs
        .get(&row.verb)
        .and_then(|v| v.decl.money.as_ref())
    {
        let declared_unit = match &money.quote {
            core_pack_api::Quote::Input { unit } | core_pack_api::Quote::Setting { unit, .. } => {
                unit
            }
        };
        if declared_unit.as_str() != "line.unit_of_payer" && line.unit.name != *declared_unit {
            return Err((conflict(), None));
        }
    }
    if line.issuer == MachineId(gate.machine) {
        core_line::check_issuer(
            view,
            &line.line,
            line.generation,
            &effect::this_machine(gate),
        )
        .map_err(|r| (r, None))?;
        if gate.tables.keys.get(&core_line::KEY_CAP).is_some() {
            let cap = budget::limit_in(gate, view, &line).map_err(|r| (r, None))?;
            let room = budget::Room::on_line(view, &line, cap, 0)
                .map_err(|r| (limits::hold_error(r), None))?;
            if room.short() {
                return Err((no_room(), None));
            }
        }
    }
    Ok(())
}

/// Re-verifies all three halves at dispatch time for a non-named awaited metered send
/// (`meter_awaited_send`, `m.auto_settle == true`) before a single byte leaves:
/// 1. Live hold, line consistency, and `line.cap` room;
/// 2. Current `port.meter_quote` matching the reserved quote;
/// 3. Live `gate.ports.named_issuer` against current `budget.limits`.
#[allow(clippy::result_large_err)]
fn verify_awaited_dispatch(
    gate: &Gate,
    row: &IntentRow,
    m: &Meter,
    times: Times,
) -> Result<(), (Refusal, Option<EgressDecision>)> {
    let read = gate.read_state(times);
    let view = &read.snapshot;
    let effect = row.key.sent_under();
    let line_id = m.admission.lease.line;
    let amount = m.quote.request.hold.amount;
    let (policy_version, policy_digest) = decision::policy_stamp(gate, view, Some(line_id));
    let mk_decision =
        |word: Name, quote_amount: u64, room: Option<u64>, shortfall: Option<u64>| EgressDecision {
            effect,
            call: row.key.call,
            verb: row.verb.clone(),
            place: row.place,
            person: Some(m.quote.person),
            provider: Some(m.quote.provider.clone()),
            account: Some(m.quote.account.clone()),
            line: Some(line_id),
            hold: row.hold,
            quote_amount: Some(quote_amount),
            room,
            shortfall,
            policy_version,
            policy_digest,
            outcome: EgressOutcome::Denied,
            word: Some(word),
            at: times.authority,
        };

    if let Err(r) = m.current(view) {
        return Err((r.clone(), Some(mk_decision(r.word, amount, None, None))));
    }
    let line = match m.quote.line(gate, view) {
        Ok(line) if line.payer == m.payer => line,
        Ok(_) => {
            let r = unavailable();
            return Err((r.clone(), Some(mk_decision(r.word, amount, None, None))));
        }
        Err(r) => return Err((r.clone(), Some(mk_decision(r.word, amount, None, None)))),
    };
    let line_cap_val = if gate.tables.keys.get(&core_line::KEY_CAP).is_some() {
        match budget::limit_in(gate, view, &line) {
            Ok(cap) => Some(cap),
            Err(r) => return Err((r.clone(), Some(mk_decision(r.word, amount, None, None)))),
        }
    } else {
        None
    };
    let line_cap = match line_cap_val {
        Some(core_line::Cap::AtMost(n)) => Some(n),
        _ => None,
    };
    let line_room = line_cap.and_then(|cap| {
        core_line::read_line_count(view, &line.line).ok().map(|c| {
            let other_held = c.held.saturating_sub(amount);
            let other_used = other_held.saturating_add(c.spent);
            cap.saturating_sub(other_used)
        })
    });
    let mut room_seen = line_room;
    let mut shortfall_seen = room_seen.map(|rm| amount.saturating_sub(rm));

    // Re-run `port.meter_quote` at dispatch time and require exact match with the reserved quote.
    let port = match gate.ports.outside.get(&row.port) {
        Some(port) if port.meters_operation(row.operation.as_ref()) => port.clone(),
        _ => {
            let r = unavailable();
            return Err((
                r.clone(),
                Some(mk_decision(r.word, amount, room_seen, shortfall_seen)),
            ));
        }
    };
    let mut fresh_quote = match port.meter_quote(
        &read,
        row.key.call,
        m.quote.person,
        row.place,
        row.operation.as_ref(),
        &row.request,
        times.authority,
    ) {
        Ok(q) => q,
        Err(r) => {
            return Err((
                r.clone(),
                Some(mk_decision(r.word, amount, room_seen, shortfall_seen)),
            ));
        }
    };
    fresh_quote.person = m.quote.person;
    if fresh_quote != m.quote {
        let r = unavailable();
        let fresh_amt = fresh_quote.request.hold.amount;
        let fresh_sf = room_seen.map(|rm| fresh_amt.saturating_sub(rm));
        return Err((
            r.clone(),
            Some(mk_decision(r.word, fresh_amt, room_seen, fresh_sf)),
        ));
    }

    // Re-verify live `budget.limits` through `gate.ports.named_issuer`.
    if let Some(issuer) = gate.ports.named_issuer.as_ref().cloned() {
        let verified =
            match effect::verified_limits(&read, row.actor, row.for_whom, effect, issuer.reads()) {
                Ok(v) => v,
                Err(r) => {
                    return Err((
                        r.clone(),
                        Some(mk_decision(r.word, amount, room_seen, shortfall_seen)),
                    ));
                }
            };
        let active_uses = match active_uses_for_issuer(gate, &read, effect) {
            Ok(u) => u,
            Err(r) => {
                return Err((
                    r.clone(),
                    Some(mk_decision(r.word, amount, room_seen, shortfall_seen)),
                ));
            }
        };
        let (policy_room, _) = decision::room_and_shortfall(
            &verified.bytes,
            &fresh_quote,
            row.place,
            line.payer,
            times.authority,
            line_cap,
            &active_uses,
            None,
            None,
        );
        room_seen = match (policy_room, line_room) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        shortfall_seen = room_seen.map(|rm| amount.saturating_sub(rm));
        let facts = crate::host::named::Facts {
            sent_under: effect,
            key: row.port.clone(),
            name: fresh_quote.provider.clone(),
            digest: row.request_digest,
            transport: core_pack_api::outside::named::Transport::Json,
            quote: core_pack_api::outside::named::Quote::default(),
            reported: core_pack_api::outside::named::Reported::default(),
        };
        let context = crate::host::named::IssuerFacts {
            line: crate::host::named::Line {
                provider: fresh_quote.provider.clone(),
                payer: line.payer,
                class: line.unit.class,
                unit: line.unit.name.clone(),
                cap: line_cap,
            },
            place: row.place,
            account: Some(fresh_quote.account.clone()),
            person: Some(fresh_quote.person),
            tree: Some(fresh_quote.person),
            project: None,
            purpose: None,
            ancestors: fresh_quote.parents.clone(),
            at: times.authority,
            active_uses,
            amount,
        };
        match issuer.issue(&verified, &facts, &context) {
            Ok(issued) => {
                if issued.scope != row.place
                    || issued.unit != line.unit
                    || issued.amount != amount
                    || (line.unit.class == UnitClass::Cash && issued.amount == 0)
                {
                    let r = conflict();
                    return Err((
                        r.clone(),
                        Some(mk_decision(r.word, amount, room_seen, shortfall_seen)),
                    ));
                }
            }
            Err(r) => {
                return Err((
                    r.clone(),
                    Some(mk_decision(r.word, amount, room_seen, shortfall_seen)),
                ));
            }
        }
    } else if line.unit.class == UnitClass::Cash
        && fresh_quote.restrictions.is_empty()
        && line_cap.is_none()
    {
        let r = unavailable();
        return Err((
            r.clone(),
            Some(mk_decision(r.word, amount, Some(0), Some(amount))),
        ));
    }

    // Re-check live `line.cap` across all holds (metered + non-metered) and full `Meter::live`.
    if let Some(cap) = line_cap_val {
        let room = budget::Room::on_line(view, &line, cap, 0).map_err(limits::hold_error);
        match room {
            Ok(r) if r.short() => {
                let err = no_room();
                return Err((
                    err.clone(),
                    Some(mk_decision(err.word, amount, room_seen, shortfall_seen)),
                ));
            }
            Err(err) => {
                return Err((
                    err.clone(),
                    Some(mk_decision(err.word, amount, room_seen, shortfall_seen)),
                ));
            }
            Ok(_) => {}
        }
    }
    if let Err(err) = m.live(gate, view, times.authority) {
        return Err((
            err.clone(),
            Some(mk_decision(err.word, amount, room_seen, shortfall_seen)),
        ));
    }
    Ok(())
}

/// The row the paying act named to the fill whose request is journalled here, at the version that fill was
/// admitted at. A fill that was held is journalled under its held act, which keeps the same row.
fn named_row(view: &dyn View, origin: &Origin) -> Option<(RowKey, Id)> {
    let of_a_fill = |origin: &Origin| match origin {
        Origin::Nested {
            fills: Some(_),
            bound,
            ..
        } => bound.last().cloned(),
        _ => None,
    };
    match origin {
        Origin::HeldResume(held) => of_a_fill(&call::read_held(view, held)?.0.origin.thaw()),
        nested => of_a_fill(nested),
    }
}

/// Whether the first send of a paid request may start.
pub(crate) enum Release {
    Go,
    /// The act that pays has not ended: its own writes are not in the store yet.
    Wait,
    Refuse(Refusal),
}

/// A fill commits its request before the act that called it commits its own rows. When that act named a row to the
/// fill, the request leaves only after the act ended done, and only while the row stands as the fill was admitted
/// with it or as that act itself wrote it. The Gate compares versions and ends; what the row says is its pack's.
/// An act kept waiting on the answer of this very request (MW-1) ends only after it: its wait is in the store, and
/// the request leaves while the row stands.
pub(crate) fn release(view: &dyn View, row: &IntentRow) -> Result<Release, Refusal> {
    let Some(hold) = row.hold.filter(|_| row.tries == 0) else {
        return Ok(Release::Go);
    };
    let Some(effect) = pointer(view, &key(b'h', hold.0))? else {
        return Ok(Release::Go);
    };
    let (m, _) = load(view, effect)?;
    if m.bound_row.is_none() || m.call == row.key.call {
        return Ok(Release::Go);
    }
    if !m.bound_row_stands(view) {
        return Ok(Release::Refuse(call::nested::bound_row_changed()));
    }
    Ok(
        match commit::find_call(view, &m.call).map(|kept| kept.end) {
            Some(ReceiptEnd::Applied | ReceiptEnd::OutcomeRecorded) => Release::Go,
            Some(ReceiptEnd::Refused | ReceiptEnd::Dropped) => Release::Refuse(conflict()),
            _ if crate::live::awaited_key(view, m.call) == Some(row.key) => Release::Go,
            _ => Release::Wait,
        },
    )
}

impl Meter {
    /// The row named to the metered fill is the admitted one: at its admitted version, or last written by the act
    /// that pays, whose own commit expected it so.
    pub(super) fn bound_row_stands(&self, view: &dyn View) -> bool {
        let Some((key, version)) = &self.bound_row else {
            return true;
        };
        let written_by_the_payer = |row: &core_rows::store::Row| {
            self.intent.is_some_and(|i| i.call != self.call)
                && stored(view, &ReceiptId(row.stamp.basis)).is_ok_and(|r| r.call == self.call)
        };
        view.get(key).is_some_and(|row| {
            row.place == self.place && (row.version() == *version || written_by_the_payer(&row))
        })
    }
    fn went_back(&self) -> bool {
        matches!(self.closed, Some((End::NotSent { .. }, _)))
    }
    fn one_bill(&mut self, call: CallId) -> Result<(), Refusal> {
        if *self.bill.get_or_insert(call) != call {
            return Err(conflict());
        }
        Ok(())
    }
    // Incrementing tries before a send keeps the intent written. The issuer treats
    // a crash there conservatively, but the start receipt is not an unknown outcome.
    fn recorded_stage(&self, intent: Option<&IntentRow>) -> Stage {
        match intent {
            Some(i) if i.state == IntentState::IntentWritten => Stage::Intended,
            _ => self.stage(intent),
        }
    }
    fn advance(
        &mut self,
        gate: &Gate,
        view: &dyn View,
        plan: &CommitPlan,
        receipt: ReceiptId,
        times: Times,
    ) -> Result<Batch, Refusal> {
        let now = times.authority;
        let call = plan.header.call;
        let mut current = self.intent(view)?;
        let before = self.recorded_stage(current.as_ref());
        for d in drafts(&plan.batch).filter(|d| d.kind == crate::kinds::KIND_INTENT) {
            let intent: IntentRow = core_rows::form::decode(&d.body).map_err(|_| unavailable())?;
            self.note_intent(&intent, now)?;
            if self.bound_row.is_none() && intent.key.call != self.call {
                self.bound_row = named_row(view, &plan.header.origin);
            }
            current = Some(intent);
        }
        if plan.end == ReceiptEnd::Applied
            && call != self.call
            && gate
                .verbs
                .get(&plan.header.verb)
                .is_some_and(|v| v.entry.decl.money.is_some())
        {
            self.one_bill(call)?;
        }
        if plan.end == ReceiptEnd::Applied
            && self.intent.is_none()
            && (call == self.call || self.bill == Some(call))
        {
            self.started.get_or_insert(now);
        }
        let after = self.recorded_stage(current.as_ref());
        if after == before {
            return Ok(Batch::new());
        }
        let transition = match after {
            Stage::Intended => Transition::Intended,
            Stage::Accepted => Transition::Accepted,
            Stage::Unknown => Transition::Unknown,
            _ => return Err(conflict()),
        };
        self.append(view, (call, receipt, times.recording), transition)
    }
    fn note_intent(&mut self, i: &IntentRow, now: Moment) -> Result<(), Refusal> {
        if self.intent.is_none() && self.started.is_some() {
            return Err(conflict());
        }
        self.one_bill(i.key.call)?;
        if i.hold != Some(self.admission.lease.hold) || i.key.number != 0 || i.tries > 1 {
            return Err(conflict());
        }
        if self.intent.is_some_and(|k| k != i.key) {
            return Err(conflict());
        }
        self.intent = Some(i.key);
        if i.tries > 0 {
            self.started.get_or_insert(now);
        }
        Ok(())
    }
}

// At the one writer, add the link to the *same* change as the intent, held
// continuation or answer. No scan of timestamps or guessed receipt ordering.
pub(crate) fn transition(
    gate: &Gate,
    view: &dyn View,
    plan: &CommitPlan,
    receipt: ReceiptId,
    times: Times,
) -> Result<Batch, Refusal> {
    let batch = &plan.batch;
    if drafts(batch).any(|d| d.kind == TABLE) {
        named::check_join(view, plan, receipt)?;
        return Ok(Batch::new());
    } // reservation or verified end
    // Even a manual Line give-back or write-off must not consume an issuer lease.
    for d in drafts(batch).filter(|d| d.kind == core_line::KIND_HOLD) {
        if let Some(id) = Id::from_stored(&d.key.key)
            && metered_hold(view, &HoldId(id))
        {
            return Err(conflict());
        }
    }
    let call = plan.header.call;
    let k = key(b'c', call.0);
    let linked = pointer(view, &k)?;
    let Some(effect) = gate.metered.or(linked) else {
        return Ok(Batch::new());
    };
    let (mut m, version) = load(view, effect)?;
    // An act whose reservation went back still ends, refused or dropped, and writes no request.
    let ends = matches!(plan.end, ReceiptEnd::Refused | ReceiptEnd::Dropped)
        && drafts(batch).all(|d| d.kind != crate::kinds::KIND_INTENT);
    if ends && linked == Some(effect) && m.went_back() {
        return Ok(Batch::new());
    }
    if m.terminal().is_some() || linked.is_some_and(|id| id != effect) {
        return Err(conflict());
    }
    let change = m.advance(gate, view, plan, receipt, times)?;
    m.receipts.push(receipt);
    let mut extra = m.write(Expected::Version(version))?.and(change);
    if linked.is_none() {
        extra = extra.expect(k.clone(), Expected::Absent).put(m.link(k))
    }
    Ok(extra)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome};
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::{self, CoreCommit};
    use core_decls::secret::{RequestClass, RequestShape};
    use core_decls::setting::Loss;
    use core_line::{HoldRequest, LineSpec, Unit};
    use core_pack_api::{
        ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, PortDecl, PortOperation,
        Quote as PackQuote, Reach, Undo, VerbDecl, Version,
    };
    use proofs_harness::{claim, hold};
    use std::sync::Arc;

    const PACK: Name = Name::new("egressfix");
    const VERB_PRICED: Name = Name::new("egressfix.priced");
    const VERB_PLAIN: Name = Name::new("egressfix.plain");
    const PORT: Name = Name::new("egressfix.port");
    const OP_METERED: Name = Name::new("egressfix.port.metered");
    const OP_SEND: Name = Name::new("egressfix.port.send");
    const FORM: Name = Name::new("egressfix.form");
    const EFF: Name = Name::new("egressfix.eff");
    const UNIT: Name = Name::new("egressfix.cents");

    fn decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFF,
            guarded: false,
        }];
        d.ports_offered = vec![
            PortDecl::new(PORT, FORM, FORM)
                .with(PortOperation::new(
                    OP_METERED,
                    Reach::EffectOutside,
                    FORM,
                    FORM,
                ))
                .with(PortOperation::new(
                    OP_SEND,
                    Reach::EffectOutside,
                    FORM,
                    FORM,
                )),
        ];
        d.requests.shapes = vec![
            RequestShape {
                host: "pay.example".into(),
                method: "POST".into(),
                path: "/charge".into(),
                class: RequestClass::Pay,
            },
            RequestShape {
                host: "pay.example".into(),
                method: "POST".into(),
                path: "/ping".into(),
                class: RequestClass::Send,
            },
        ];
        let mut priced = VerbDecl::write(
            VERB_PRICED,
            FORM,
            FORM,
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[EFF],
        )
        .calling(PORT, OP_SEND);
        priced.losses = vec![Loss::MoneyLeaving];
        priced.money = Some(MoneyOut {
            quote: PackQuote::Input { unit: UNIT },
            payer: PayerLine::Input,
        });
        let plain = VerbDecl::write(
            VERB_PLAIN,
            FORM,
            FORM,
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[EFF],
        )
        .calling(PORT, OP_SEND)
        .calling(PORT, OP_METERED);
        d.verbs = vec![priced, plain];
        d
    }

    struct StubBody;
    impl CompiledBody for StubBody {
        fn pin(&self) -> Pin {
            decl().pin()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![])
        }
    }

    struct MeteredPort;
    impl OutsidePort for MeteredPort {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Failed {
                why: "unexpected".into(),
            }
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn meters_operation(&self, op: Option<&Name>) -> bool {
            op == Some(&OP_METERED)
        }
    }

    fn at(ms: u64) -> Times {
        Times {
            authority: Moment(ms),
            recording: Moment(ms),
        }
    }

    fn open_gate() -> Gate {
        let mut ports = crate::Ports::default();
        ports.outside.insert(PORT, Arc::new(MeteredPort));
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![decl()],
            bodies: vec![Arc::new(StubBody)],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(1000),
        })
        .unwrap();
        let install_call = CallId::of(&[b"install-egressfix"]);
        let req = CallReq {
            call: install_call,
            verb: Name::new("pack.install"),
            input: core_pack_api::ActInput {
                args: decl().encode(),
                ..Default::default()
            }
            .encode(),
            presented: gate.present_signing_key(install_call, at(1010)).unwrap(),
            place: core_vault::log::log_place(),
            for_whom: None,
        };
        assert!(matches!(gate.call(req, at(1010)), CallAnswer::Done { .. }));
        gate.tick(at(1020), crate::tick::TickBudget::default());
        gate
    }

    fn intent_row(
        gate: &Gate,
        tag: &str,
        verb: Name,
        op: Option<Name>,
        path: &str,
        hold: Option<HoldId>,
    ) -> IntentRow {
        let call = CallId::of(&[tag.as_bytes()]);
        let key = IntentKey { call, number: 0 };
        let frame = RequestFrame {
            host: "pay.example".into(),
            method: "POST".into(),
            path: path.into(),
            ..Default::default()
        }
        .encode();
        let owner = core_decls::grant::Holder::person(gate.first_person().unwrap());
        IntentRow {
            key,
            verb,
            actor: owner,
            for_whom: owner,
            place: core_vault::log::log_place(),
            under: vec![],
            outer: None,
            port: PORT,
            request: frame.clone(),
            request_digest: effect::rows::request_digest(&PORT, &frame),
            hold,
            idempotent_outside: Some(false),
            answer_bound: None,
            carried: None,
            state: IntentState::IntentWritten,
            work: key.work(),
            tries: 1,
            ask: None,
            again_by: None,
            used: None,
            outcome: None,
            not_here_reported: false,
            written: Moment(1100),
            told: None,
            operation: op,
            bound: None,
            look_up: Some(false),
            sent_by: None,
            never_sent_again: true,
            called_by: None,
            read: vec![],
            until: None,
            paid_charge: None,
            reservation: None,
            not_here_since: None,
            reissued: None,
            bound_call: None,
            ask_round: 0,
            last_try_verified_not_there: false,
        }
    }

    #[test]
    fn before_send_refuses_missing_dead_wrong_unit_and_over_tightened_holds() {
        let mut gate = open_gate();
        let place = core_vault::log::log_place();
        let owner = gate.first_person().unwrap().0;

        // 1. Missing hold on RequestClass::Pay (no login) -> PAID_WITHOUT_HOLD.
        let pay_no_hold = intent_row(
            &gate,
            "pay-no-hold",
            VERB_PLAIN,
            Some(OP_SEND),
            "/charge",
            None,
        );
        let err = before_send(&gate, &gate.store.snapshot(), &pay_no_hold, at(1200)).unwrap_err();
        assert_eq!(err.word, core_secret::words::PAID_WITHOUT_HOLD);

        // 2. Missing hold on priced verb (even on Send path) -> meter_unavailable.
        let priced_no_hold = intent_row(
            &gate,
            "priced-no-hold",
            VERB_PRICED,
            Some(OP_SEND),
            "/ping",
            None,
        );
        let err =
            before_send(&gate, &gate.store.snapshot(), &priced_no_hold, at(1200)).unwrap_err();
        assert_eq!(err.word, unavailable().word);

        // 3. Missing hold on metered port operation -> meter_unavailable.
        let metered_no_hold = intent_row(
            &gate,
            "metered-no-hold",
            VERB_PLAIN,
            Some(OP_METERED),
            "/ping",
            None,
        );
        let err =
            before_send(&gate, &gate.store.snapshot(), &metered_no_hold, at(1200)).unwrap_err();
        assert_eq!(err.word, unavailable().word);

        // 4. Plain unpriced, non-Pay, non-metered send passes without hold.
        let plain = intent_row(&gate, "plain-ok", VERB_PLAIN, Some(OP_SEND), "/ping", None);
        before_send(&gate, &gate.store.snapshot(), &plain, at(1200)).unwrap();

        // Open a Cash line and take a live hold of 10.
        let spec = LineSpec {
            payer: owner,
            issuer: Some(MachineId(gate.machine)),
            unit: Unit::new(UnitClass::Cash, UNIT),
            place,
        };
        let (line, open_batch) = core_line::open_line(
            &gate.store.snapshot(),
            &effect::this_machine(&gate),
            &spec,
            owner,
        )
        .unwrap();
        let open_commit = CoreCommit::new(&gate, Name::new("test.line"), b"open").batch(open_batch);
        tick::land(&mut gate, open_commit, at(1210)).unwrap();
        let good_call = CallId::of(&[b"good-priced"]);
        let req = HoldRequest {
            line,
            amount: 10,
            unit: spec.unit.clone(),
            held_for: HeldFor::Act(good_call.0),
        };
        let core_line::HoldAnswer::Held { batch, hold } = core_line::hold(
            &gate.store.snapshot(),
            &effect::this_machine(&gate),
            &req,
            core_line::Cap::Uncapped,
            None,
        )
        .unwrap() else {
            panic!("expected Held");
        };
        let hold_commit = CoreCommit::new(&gate, Name::new("test.hold"), b"hold").batch(batch);
        tick::land(&mut gate, hold_commit, at(1220)).unwrap();

        // 5. Bare hold on metered port is refused (metered port requires meter admission).
        let bare_on_metered = intent_row(
            &gate,
            "good-priced",
            VERB_PLAIN,
            Some(OP_METERED),
            "/ping",
            Some(hold.hold),
        );
        assert_eq!(
            before_send(&gate, &gate.store.snapshot(), &bare_on_metered, at(1230))
                .unwrap_err()
                .word,
            unavailable().word
        );

        // 6. Wrong act reusing another act's hold is refused.
        let wrong_act = intent_row(
            &gate,
            "different-act",
            VERB_PRICED,
            Some(OP_SEND),
            "/charge",
            Some(hold.hold),
        );
        assert_eq!(
            before_send(&gate, &gate.store.snapshot(), &wrong_act, at(1230))
                .unwrap_err()
                .word,
            conflict().word
        );

        // 7. Live hold on matching act passes.
        let good = intent_row(
            &gate,
            "good-priced",
            VERB_PRICED,
            Some(OP_SEND),
            "/charge",
            Some(hold.hold),
        );
        before_send(&gate, &gate.store.snapshot(), &good, at(1230)).unwrap();

        // 8. Tightening line.cap below the live hold blocks before_send with no_room.
        let cap_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &core_line::KEY_CAP,
            core_line::cap_place(&line),
            core_setting::Value::Int(5),
        )
        .unwrap();
        let cap_commit = CoreCommit::new(&gate, Name::new("test.tight"), b"cap").batch(cap_batch);
        tick::land(&mut gate, cap_commit, at(1240)).unwrap();
        assert_eq!(
            before_send(&gate, &gate.store.snapshot(), &good, at(1250))
                .unwrap_err()
                .word,
            no_room().word
        );

        // 9. Raise cap back to 20, give back the hold -> dead hold is refused.
        let raise = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &core_line::KEY_CAP,
            core_line::cap_place(&line),
            core_setting::Value::Int(20),
        )
        .unwrap();
        let gb = core_line::give_back(
            &gate.store.snapshot(),
            &effect::this_machine(&gate),
            &hold.hold,
            NotHappened::SurelyNotSent,
        )
        .unwrap();
        let gb_commit = CoreCommit::new(&gate, Name::new("test.gb"), b"gb").batch(raise.and(gb));
        tick::land(&mut gate, gb_commit, at(1260)).unwrap();
        assert_eq!(
            before_send(&gate, &gate.store.snapshot(), &good, at(1270))
                .unwrap_err()
                .word,
            conflict().word
        );
    }

    // A send priced in one unit must not leave on a hold taken in another unit.
    #[test]
    fn a_send_priced_in_one_unit_is_refused_on_a_hold_of_another_unit() {
        let mut gate = open_gate();
        let place = core_vault::log::log_place();
        let owner = gate.first_person().unwrap().0;
        let cases = [
            ("priced-right-unit", Unit::new(UnitClass::Cash, UNIT), true),
            (
                "priced-wrong-unit",
                Unit::new(UnitClass::Credit, Name::new("egressfix.seconds")),
                false,
            ),
        ];
        for (index, (tag, unit, passes)) in cases.into_iter().enumerate() {
            let ms = 1200 + 10 * index as u64;
            let call = CallId::of(&[tag.as_bytes()]);
            let spec = LineSpec {
                payer: owner,
                issuer: Some(MachineId(gate.machine)),
                unit,
                place,
            };
            let (line, open_batch) = core_line::open_line(
                &gate.store.snapshot(),
                &effect::this_machine(&gate),
                &spec,
                call.0,
            )
            .unwrap();
            let open_commit =
                CoreCommit::new(&gate, Name::new("test.line"), tag.as_bytes()).batch(open_batch);
            tick::land(&mut gate, open_commit, at(ms)).unwrap();
            let Ok(core_line::HoldAnswer::Held { batch, hold }) = core_line::hold(
                &gate.store.snapshot(),
                &effect::this_machine(&gate),
                &HoldRequest {
                    line,
                    amount: 10,
                    unit: spec.unit.clone(),
                    held_for: HeldFor::Act(call.0),
                },
                core_line::Cap::Uncapped,
                None,
            ) else {
                panic!("held");
            };
            let hold_commit =
                CoreCommit::new(&gate, Name::new("test.hold"), tag.as_bytes()).batch(batch);
            tick::land(&mut gate, hold_commit, at(ms + 1)).unwrap();
            let intent = intent_row(
                &gate,
                tag,
                VERB_PRICED,
                Some(OP_SEND),
                "/charge",
                Some(hold.hold),
            );
            let got = before_send(&gate, &gate.store.snapshot(), &intent, at(ms + 2));
            if passes {
                got.unwrap();
            } else {
                assert_eq!(got.unwrap_err().word, conflict().word);
            }
        }
    }

    #[test]
    fn budget_bound_integer_shortfall_and_overflow_laws_hold() {
        use proofs_harness::proptest::prelude::any;
        let cases = (any::<u64>(), any::<u64>(), any::<u64>());
        let result = hold("integer bound laws", cases, |(held, spent, cap)| {
            let bound = budget::Bound {
                used: LineCount { held, spent },
                cap,
            };
            match held.checked_add(spent) {
                None => claim(bound.total().is_err(), "overflow must fail closed")?,
                Some(total) => {
                    claim(bound.total() == Ok(total), "exact integer sum")?;
                    claim(
                        bound.left() == i128::from(cap) - i128::from(total),
                        "exact signed shortfall without wrap",
                    )?;
                }
            }
            Ok(())
        });
        assert!(result.is_ok(), "{result:?}");
    }
}
