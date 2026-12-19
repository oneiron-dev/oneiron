//! Admission is serialized by &mut Gate. Check the same snapshot that Line uses,
//! and carry its policy versions into the reservation batch.
use super::*;
use core_line::{Cap, LineRow};

pub(super) fn hold_error(r: Refusal) -> Refusal {
    use core_line::words;
    if [
        words::OVER_CAP,
        words::OVER_GRANT_MAXIMUM,
        words::COUNT_OVERFLOW,
        words::WORK_HAS_A_HELD_HOLD,
    ]
    .contains(&r.word)
    {
        return no_room();
    }
    if r.word == words::ACT_HAS_A_HOLD {
        return conflict();
    }
    r
}

pub(super) fn still_authorized(gate: &Gate, under: &[Id], now: Moment) -> Result<(), Refusal> {
    commit::power_still_stands(&gate.folded, under)?;
    if under
        .iter()
        .any(|id| core_grant::lapse_due(&gate.folded.grant, &core_grant::GrantId(*id), now))
    {
        return Err(unavailable());
    }
    Ok(())
}

fn canonical(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control)
}

impl Quote {
    fn check_price(&self, now: Moment) -> Result<(), Refusal> {
        let h = &self.request.hold;
        if h.amount == 0
            || self.quantum_ms == 0
            || self.units == 0
            || !canonical(&self.provider)
            || !canonical(&self.account)
        {
            return Err(unavailable());
        }
        let ms = match self.mode {
            Mode::Measured => return Ok(()),
            Mode::Turn { until, .. } => until.0.checked_sub(now.0).ok_or_else(unavailable)?,
            Mode::Job { maximum_ms, .. } => maximum_ms,
        };
        if h.unit.class != UnitClass::Credit
            || self.quantum_ms != 1000
            || self.units != 1
            || h.amount != ms.div_ceil(1000)
        {
            return Err(unavailable());
        }
        Ok(())
    }
    fn slots(&self) -> Option<u32> {
        match self.mode {
            Mode::Measured => None,
            Mode::Turn { slots, .. } | Mode::Job { slots, .. } => Some(slots),
        }
    }
    fn includes(&self, scope: &Scope, other: &Quote) -> bool {
        match scope {
            Scope::Provider => true,
            Scope::Account => self.account == other.account,
            Scope::Person(p) => other.person == *p,
            Scope::Tree(p) => other.person == *p || other.parents.contains(p),
        }
    }
    fn live_try(&self, view: &dyn View, call: CallId) -> Result<Batch, Refusal> {
        let HeldFor::Try { work, try_id } = self.request.hold.held_for else {
            return if self.request.hold.held_for == HeldFor::Act(call.0) {
                Ok(Batch::new())
            } else {
                Err(conflict())
            };
        };
        let work = core_run::WorkId(work);
        let tr = core_run::open_try_of(view, work).ok_or_else(unavailable)?;
        if tr.id().0 != try_id || tr.record().act != call.0 || tr.work() != work {
            return Err(conflict());
        }
        if !matches!(
            tr.state(),
            core_run::TryState::Ready | core_run::TryState::Claimed | core_run::TryState::Running
        ) {
            return Err(unavailable());
        }
        let mut batch = Batch::new();
        for k in [core_run::try_key(tr.id()), core_run::work_key(work)] {
            let v = view.get(&k).ok_or_else(unavailable)?.version();
            batch = batch.expect(k, Expected::Version(v));
        }
        Ok(batch)
    }
    pub(super) fn line(&self, gate: &Gate, view: &dyn View) -> Result<LineRow, Refusal> {
        let h = &self.request.hold;
        let line = core_line::read_line(view, &h.line).ok_or_else(unavailable)?;
        if self.request.issuer != MachineId(gate.machine)
            || line.issuer != self.request.issuer
            || line.generation != self.request.generation
            || line.unit != h.unit
        {
            return Err(unavailable());
        }
        core_line::check_issuer(
            view,
            &line.line,
            line.generation,
            &effect::this_machine(gate),
        )?;
        Ok(line)
    }
}

pub(super) fn authorize(
    gate: &Gate,
    view: &dyn View,
    q: &Quote,
    j: &judge::Judged,
) -> Result<LineRow, Refusal> {
    let line = q.line(gate, view)?;
    let h = &q.request.hold;
    if j.for_whom.person_id() != Some(q.person) {
        return Err(unavailable());
    }
    if j.power
        .allowed
        .line_maxima
        .get(&h.line.0)
        .is_some_and(|limit| *limit < h.amount)
    {
        return Err(no_room());
    }
    // When the verb itself declares a price it must agree with the host, including after hooks.
    if let judge::Money::Hold {
        line: bill,
        amount,
        unit,
        ..
    } = &j.money
    {
        if bill.line != line.line || *unit != h.unit.name || *amount != h.amount {
            return Err(conflict());
        }
    } else if j.verb.money.is_some() {
        return Err(unavailable());
    }
    Ok(line)
}

fn meters(view: &dyn View, q: &Quote, payer: Id) -> Result<Vec<Meter>, Refusal> {
    let mut same = Vec::new();
    for (_, row) in view.scan(&TABLE, b"e") {
        let m: Meter = row.read_in_form().map_err(|_| unavailable())?;
        if m.payer == payer
            && m.quote.provider == q.provider
            && m.quote.request.hold.unit == q.request.hold.unit
        {
            same.push(m)
        }
    }
    Ok(same)
}

fn occupied(all: &[Meter], q: &Quote) -> Result<u32, Refusal> {
    let using = all.iter().filter(|m| {
        m.closed.is_none() && m.quote.slots().is_some() && m.quote.account == q.account
    });
    u32::try_from(using.count()).map_err(|_| no_room())
}
pub(super) fn slots(view: &dyn View, q: &Quote, payer: Id) -> Result<u32, Refusal> {
    if q.slots().is_none() {
        return Ok(0);
    }
    occupied(&meters(view, q, payer)?, q)
}

impl Meter {
    fn exposure(&self) -> u64 {
        match &self.closed {
            Some((_, h)) => h.charged,
            None => self.quote.request.hold.amount,
        }
    }
    pub(super) fn live(&self, gate: &Gate, view: &dyn View, now: Moment) -> Result<(), Refusal> {
        self.current(view)?;
        let q = &self.quote;
        if now < self.reserved || matches!(q.mode,Mode::Turn{until,..} if now>=until) {
            return Err(unavailable());
        }
        let line = q.line(gate, view)?;
        if line.payer != self.payer {
            return Err(unavailable());
        }
        q.live_try(view, self.call)?;
        let source = stored(view, &self.admission.receipt)?;
        still_authorized(gate, &source.under, now)?;
        let count = core_line::read_line_count(view, &line.line)?;
        let total = count.held.checked_add(count.spent).ok_or_else(no_room)?;
        if matches!(core_line::cap_in_force(view,&gate.tables.keys,&line)?,Cap::AtMost(cap) if total>cap)
        {
            return Err(no_room());
        }
        policy(view, q, self.payer, false)?;
        Ok(())
    }
}

// Once the issuer has seen an applicable policy, a new caller cannot silently
// drop it, or name more room under the same revision.
fn retained(q: &Quote, previous: &Quote) -> bool {
    previous
        .restrictions
        .iter()
        .filter(|r| previous.includes(&r.scope, q))
        .all(|old| {
            q.restrictions.iter().any(|r| {
                r.row == old.row
                    && r.scope == old.scope
                    && (r.version != old.version || r.cap <= old.cap)
            })
        })
}
fn policy(view: &dyn View, q: &Quote, payer: Id, adding: bool) -> Result<Batch, Refusal> {
    let all = meters(view, q, payer)?;
    if let Some(max) = q.slots() {
        let used = occupied(&all, q)?;
        if used.checked_add(u32::from(adding)).is_none_or(|n| n > max) {
            return Err(no_room());
        }
    }
    if !all.iter().all(|m| retained(q, &m.quote)) {
        return Err(unavailable());
    }
    let mut checks = Batch::new();
    for r in &q.restrictions {
        if !q.includes(&r.scope, q) || view.get(&r.row).is_none_or(|v| v.version() != r.version) {
            return Err(unavailable());
        }
        let sum = all
            .iter()
            .filter(|m| q.includes(&r.scope, &m.quote))
            .try_fold(if adding { q.request.hold.amount } else { 0 }, |n, m| {
                n.checked_add(m.exposure())
            });
        if sum.is_none_or(|n| n > r.cap) {
            return Err(no_room());
        }
        checks = checks.expect(r.row.clone(), Expected::Version(r.version));
    }
    Ok(checks)
}

pub(super) fn reservation(
    view: &dyn View,
    q: &Quote,
    payer: Id,
    call: CallId,
    now: Moment,
) -> Result<Batch, Refusal> {
    q.check_price(now)?;
    let mut batch = q.live_try(view, call)?.and(policy(view, q, payer, true)?);
    let h = &q.request.hold;
    let count = core_line::read_line_count(view, &h.line)?;
    count
        .held
        .checked_add(count.spent)
        .and_then(|n| n.checked_add(h.amount))
        .ok_or_else(no_room)?;
    // hold_as pins the current generation and line. Also pin the older counts in the aggregate.
    for (k, row) in view.scan(&core_line::TABLE_COUNT, &h.line.0.to_stored()) {
        let k = RowKey::new(core_line::TABLE_COUNT, k);
        if k != core_line::count_key(&h.line, q.request.generation) {
            batch = batch.expect(k, Expected::Version(row.version()))
        }
    }
    Ok(batch)
}
