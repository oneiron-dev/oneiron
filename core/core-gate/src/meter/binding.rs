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

pub(crate) fn at_entry(gate: &Gate, view: &dyn View, call: CallId) -> Result<(), Refusal> {
    if let Some(effect) = pointer(view, &key(b'c', call.0))?
        && gate.metered != Some(effect)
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
    if m.closed.is_some() || (f.call == m.call && m.request != f.request) {
        return Err(conflict());
    }
    Ok(Some(effect))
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

pub(crate) fn before_send(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    times: Times,
) -> Result<(), Refusal> {
    let Some(hold) = row.hold else { return Ok(()) };
    let Some(effect) = pointer(view, &key(b'h', hold.0))? else {
        return Ok(());
    };
    let (m, _) = load(view, effect)?;
    if named::exists(view, effect) || m.intent != Some(row.key) || row.tries != 1 {
        return Err(conflict());
    }
    limits::still_authorized(gate, &row.under, times.authority)?;
    m.live(gate, view, times.authority)
}

impl Meter {
    fn one_bill(&mut self, call: CallId) -> Result<(), Refusal> {
        if *self.bill.get_or_insert(call) != call {
            return Err(conflict());
        }
        Ok(())
    }
    fn note_intent(&mut self, i: IntentRow, now: Moment) -> Result<(), Refusal> {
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
    now: Moment,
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
    if m.closed.is_some() || linked.is_some_and(|id| id != effect) {
        return Err(conflict());
    }
    for d in drafts(batch).filter(|d| d.kind == crate::kinds::KIND_INTENT) {
        let intent: IntentRow = core_rows::form::decode(&d.body).map_err(|_| unavailable())?;
        m.note_intent(intent, now)?;
    }
    if plan.end == ReceiptEnd::Applied
        && call != m.call
        && gate
            .verbs
            .get(&plan.header.verb)
            .is_some_and(|v| v.entry.decl.money.is_some())
    {
        m.one_bill(call)?;
    }
    if plan.end == ReceiptEnd::Applied
        && m.intent.is_none()
        && (call == m.call || m.bill == Some(call))
    {
        m.started.get_or_insert(now);
    }
    m.receipts.push(receipt);
    let mut extra = m.write(Expected::Version(version))?;
    if linked.is_none() {
        extra = extra.expect(k.clone(), Expected::Absent).put(m.link(k))
    }
    Ok(extra)
}
