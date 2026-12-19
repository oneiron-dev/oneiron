//! Admission is serialized by &mut Gate. Check the same snapshot that Line uses,
//! and carry its policy versions into the reservation batch.
use super::*;
use core_line::LineRow;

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
        policy(view, q, gate, &line, false, now)?;
        Ok(())
    }
}

// Once the issuer has seen an applicable policy, a new caller cannot silently
// drop it, or name more room under the same revision.
fn is_other_line_setting(r: &Restriction, line: LineId) -> bool {
    if r.row.table != core_setting::TABLE_VALUE {
        return false;
    }
    matches!(
        core_setting::slot_of_row_key(&r.row).map(|s| s.place),
        Some(core_setting::SettingPlace::Item(id)) if id != line.0
    )
}

fn retained(q: &Quote, previous: &Quote) -> bool {
    previous
        .restrictions
        .iter()
        .filter(|r| !is_other_line_setting(r, q.request.hold.line))
        .filter(|r| previous.includes(&r.scope, q))
        .all(|old| {
            q.restrictions.iter().any(|r| {
                r.row == old.row
                    && r.scope == old.scope
                    && (r.version != old.version || r.cap <= old.cap)
            })
        })
}

fn policy(
    view: &dyn View,
    q: &Quote,
    gate: &Gate,
    line: &LineRow,
    adding: bool,
    now: Moment,
) -> Result<(Batch, budget::Room), Refusal> {
    let all = meters(view, q, line.payer)?;
    if !all.iter().all(|m| retained(q, &m.quote)) {
        return Err(unavailable());
    }
    let id = q.request.hold.line;
    let draw = if adding { q.request.hold.amount } else { 0 };
    let cap = budget::limit_in(gate, view, line)?;
    let mut room = budget::Room::on_line(view, line, cap, draw).map_err(hold_error)?;
    let mut checks = budget::pin(view, periods_key(id));
    for rk in window_key_candidates(gate, view, id) {
        checks = checks.and(budget::pin(view, rk));
    }
    for m in &all {
        checks = checks.and(budget::pin(view, key(b'e', m.quote.effect)));
    }
    let mut window_seen: Option<RowKey> = None;
    for r in &q.restrictions {
        if !q.includes(&r.scope, q) || view.get(&r.row).is_none_or(|v| v.version() != r.version) {
            return Err(unavailable());
        }
        checks = checks.expect(r.row.clone(), Expected::Version(r.version));
        let used = if r.row.table == core_setting::TABLE_VALUE {
            if window_seen.is_some() {
                return Err(unavailable());
            }
            let (period, count, extra) = apply_window(view, q, gate, line, r, adding, now)?;
            room.period = period;
            checks = checks.and(extra);
            window_seen = Some(r.row.clone());
            count
        } else {
            scoped(&all, q, &r.scope)?
        };
        room.include(budget::Bound { used, cap: r.cap })
            .map_err(hold_error)?;
    }
    require_window(gate, view, id, window_seen.as_ref())?;
    check_slots(&all, q, adding, room.short())?;
    Ok((checks, room))
}

fn check_slots(all: &[Meter], q: &Quote, adding: bool, too_large: bool) -> Result<(), Refusal> {
    if too_large && !adding {
        return Err(no_room());
    }
    // Slot alone never reaches the budget transition. A genuine shortfall must
    // still pass the Line checks even when there are no more slots either.
    if let Some(max) = q.slots() {
        let used = occupied(all, q)?;
        if used.checked_add(u32::from(adding)).is_none_or(|n| n > max) && !(adding && too_large) {
            return Err(no_room());
        }
    }
    Ok(())
}

fn apply_window(
    view: &dyn View,
    q: &Quote,
    gate: &Gate,
    line: &LineRow,
    r: &Restriction,
    adding: bool,
    now: Moment,
) -> Result<(u64, LineCount, Batch), Refusal> {
    if r.scope != Scope::Provider {
        return Err(unavailable());
    }
    let win = parse_window(gate, view, line.line, &r.row)?;
    if now < win.from || now >= win.until || win.cap != r.cap || win.provider != q.provider {
        return Err(unavailable());
    }
    let mut checks = budget::pin(view, core_setting::mark_row_key(&win.key));
    let interval = (win.from, win.until);
    let period = if adding {
        let (period, mapping) = intern(view, line, interval)?;
        checks = checks.and(mapping);
        period
    } else {
        lookup_period(view, line.line, interval)?.ok_or_else(unavailable)?
    };
    let (count, pinned) = window_count(view, line.line, period)?;
    Ok((period, count, checks.and(pinned)))
}

fn require_window(
    gate: &Gate,
    view: &dyn View,
    id: LineId,
    seen: Option<&RowKey>,
) -> Result<(), Refusal> {
    let bound = bound_window_rows(gate, view, id);
    if bound.len() > 1 {
        return Err(unavailable());
    }
    if let Some(required) = bound.first() {
        if seen != Some(required) {
            return Err(unavailable());
        }
        return Ok(());
    }
    if view.get(&periods_key(id)).is_some() && seen.is_none() {
        return Err(unavailable());
    }
    Ok(())
}

fn scoped(all: &[Meter], q: &Quote, scope: &Scope) -> Result<LineCount, Refusal> {
    let mut count = LineCount::default();
    for m in all.iter().filter(|m| q.includes(scope, &m.quote)) {
        if let Some((_, h)) = &m.closed {
            count.spent = count.spent.checked_add(h.charged).ok_or_else(no_room)?;
        } else {
            let amount = m.quote.request.hold.amount;
            count.held = count.held.checked_add(amount).ok_or_else(no_room)?;
        }
    }
    Ok(count)
}

pub(super) fn reservation(
    view: &dyn View,
    q: &Quote,
    gate: &Gate,
    line: &LineRow,
    call: CallId,
    times: Times,
) -> Result<(Batch, budget::Room), Refusal> {
    q.check_price(times.authority)?;
    if view.get(&budget::blocked_key(call)).is_some() || view.get(&key(b'x', q.effect)).is_some() {
        return Err(conflict());
    }
    let live = q.live_try(view, call)?;
    let (checks, room) = policy(view, q, gate, line, true, times.authority)?;
    Ok((live.and(checks), room))
}

pub(super) fn suspend(gate: &Gate, q: &Quote, times: Times) -> Result<Batch, Refusal> {
    let view = gate.store.snapshot();
    let h = &q.request.hold;
    let line = q.line(gate, &view)?;
    let k = key(b'x', q.effect);
    let mut batch = Batch::new()
        .expect(k.clone(), Expected::Absent)
        .put(Draft::of(k, TABLE, line.place, &h.held_for));
    if let HeldFor::Try { work, .. } = h.held_for {
        let tr = core_run::open_try_of(&view, core_run::WorkId(work)).ok_or_else(unavailable)?;
        if tr.state() == core_run::TryState::Running {
            let wait = core_run::WaitFor::Person(q.person);
            let here = crate::open::run_here(gate, times);
            match core_run::park(&view, &here, tr.reference(), wait) {
                Ok(parked) => batch = batch.and(parked),
                Err(r) if r.word == core_run::words::NOT_THE_EXECUTOR => {}
                Err(r) => return Err(r),
            }
        }
    }
    Ok(batch)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SignedWindow {
    pub key: Name,
    pub from: Moment,
    pub until: Moment,
    pub cap: u64,
    pub provider: String,
}

pub(crate) fn periods_key(line: LineId) -> RowKey {
    budget::key(budget::FACT, b'p', &line.0.to_stored())
}

pub(crate) fn window_key_candidates(gate: &Gate, view: &dyn View, line: LineId) -> Vec<RowKey> {
    use core_decls::setting::{PlaceKind, SetBy, Sync, ValueType};
    let place = core_setting::SettingPlace::Item(line.0);
    gate.tables
        .keys
        .iter()
        .filter(|d| {
            d.name != core_line::KEY_CAP
                && d.value_type == ValueType::Map
                && d.sync == Sync::Vault
                && d.admits(PlaceKind::Item)
                && core_setting::mark_in_force(view, &gate.tables.keys, &d.name)
                    .is_ok_and(|m| m == SetBy::Risky)
        })
        .map(|d| core_setting::value_row_key(&d.name, &place))
        .collect()
}

pub(crate) fn bound_window_rows(gate: &Gate, view: &dyn View, line: LineId) -> Vec<RowKey> {
    window_key_candidates(gate, view, line)
        .into_iter()
        .filter(|rk| view.get(rk).is_some())
        .collect()
}

pub(crate) fn parse_window(
    gate: &Gate,
    view: &dyn View,
    line: LineId,
    row_key: &RowKey,
) -> Result<SignedWindow, Refusal> {
    use core_decls::setting::{SetBy, Sync, Value, ValueType};
    if row_key.table != core_setting::TABLE_VALUE {
        return Err(unavailable());
    }
    let slot = core_setting::slot_of_row_key(row_key).ok_or_else(unavailable)?;
    if slot.key == core_line::KEY_CAP || slot.place != core_setting::SettingPlace::Item(line.0) {
        return Err(unavailable());
    }
    let decl = gate.tables.keys.get(&slot.key).ok_or_else(unavailable)?;
    if decl.sync != Sync::Vault
        || decl.value_type != ValueType::Map
        || core_setting::mark_in_force(view, &gate.tables.keys, &slot.key)? != SetBy::Risky
    {
        return Err(unavailable());
    }
    let row = view.get(row_key).ok_or_else(unavailable)?;
    let vr: core_setting::ValueRow = row.read().ok_or_else(unavailable)?;
    if vr.key != slot.key
        || vr.place != slot.place
        || vr.standing != core_setting::SlotStanding::Settled
    {
        return Err(unavailable());
    }
    let core_setting::RowValue::Set(Value::Map(map)) = vr.value else {
        return Err(unavailable());
    };
    let int = |field: &str| match map.get(field) {
        Some(Value::Int(n)) => u64::try_from(*n).map_err(|_| unavailable()),
        _ => Err(unavailable()),
    };
    let from = Moment(int("from")?);
    let until = Moment(int("until")?);
    let cap = int("cap")?;
    let provider = match map.get("provider") {
        Some(Value::Text(s)) if canonical(s) => s.clone(),
        _ => return Err(unavailable()),
    };
    if from >= until {
        return Err(unavailable());
    }
    Ok(SignedWindow {
        key: slot.key,
        from,
        until,
        cap,
        provider,
    })
}

pub(crate) fn lookup_period(
    view: &dyn View,
    line: LineId,
    interval: (Moment, Moment),
) -> Result<Option<u64>, Refusal> {
    let Some(row) = view.get(&periods_key(line)) else {
        return Ok(None);
    };
    let periods: Vec<(Moment, Moment)> = row.read().ok_or_else(unavailable)?;
    Ok(periods
        .iter()
        .position(|pair| *pair == interval)
        .map(|i| i as u64 + 1))
}

fn intern(
    view: &dyn View,
    line: &LineRow,
    interval: (Moment, Moment),
) -> Result<(u64, Batch), Refusal> {
    let key = periods_key(line.line);
    let mut periods: Vec<(Moment, Moment)> = match view.get(&key) {
        Some(row) => row.read().ok_or_else(unavailable)?,
        None => vec![],
    };
    if let Some(index) = periods.iter().position(|pair| *pair == interval) {
        return Ok((index as u64 + 1, Batch::new()));
    }
    periods.push(interval);
    let batch = Batch::new().put(Draft::of(key, budget::FACT, line.place, &periods));
    Ok((periods.len() as u64, batch))
}

pub(crate) fn active_period(
    gate: &Gate,
    view: &dyn View,
    line: LineId,
    now: Moment,
) -> Result<u64, Refusal> {
    let rows = bound_window_rows(gate, view, line);
    let [rk] = rows.as_slice() else {
        return Ok(0);
    };
    let Ok(win) = parse_window(gate, view, line, rk) else {
        return Ok(0);
    };
    if now < win.from || now >= win.until {
        return Ok(0);
    }
    Ok(lookup_period(view, line, (win.from, win.until))?.unwrap_or(0))
}

// Window amounts travel with Line, unlike the local execution journal. A late
// close changes only its original entry, even after a renewal or issuer change.
#[derive(Serialize, Deserialize)]
struct Exposure {
    period: u64,
    held: u64,
    spent: u64,
}

fn exposure_key(lease: &Lease) -> RowKey {
    let line = lease.line.0.to_stored();
    let effect = lease.effect.to_stored();
    budget::key(budget::FACT, b'e', &[&line[..], &effect].concat())
}

pub(super) fn opened(
    view: &dyn View,
    line: &LineRow,
    m: &Meter,
    period: u64,
) -> Result<Batch, Refusal> {
    if period == 0 {
        return Ok(Batch::new());
    }
    let k = exposure_key(&m.admission.lease);
    if view.get(&k).is_some() {
        return Err(conflict());
    }
    let value = Exposure {
        period,
        held: m.quote.request.hold.amount,
        spent: 0,
    };
    Ok(Batch::new()
        .expect(k.clone(), Expected::Absent)
        .put(Draft::of(k, budget::FACT, line.place, &value)))
}

pub(super) fn closed(view: &dyn View, m: &Meter) -> Result<Batch, Refusal> {
    let k = exposure_key(&m.admission.lease);
    let Some(row) = view.get(&k) else {
        return Ok(Batch::new());
    };
    let mut value: Exposure = row.read().ok_or_else(unavailable)?;
    value.held = 0;
    value.spent = m.closed.as_ref().ok_or_else(conflict)?.1.charged;
    Ok(budget::pin(view, k.clone()).put(Draft::of(k, budget::FACT, row.place, &value)))
}

pub(crate) fn window_count(
    view: &dyn View,
    id: LineId,
    period: u64,
) -> Result<(LineCount, Batch), Refusal> {
    let prefix = budget::key(budget::FACT, b'e', &id.0.to_stored());
    let mut count = LineCount::default();
    let mut checks = Batch::new();
    for (bytes, row) in view.scan(&budget::FACT, &prefix.key) {
        let value: Exposure = row.read().ok_or_else(unavailable)?;
        if value.period == period {
            count.held = count.held.checked_add(value.held).ok_or_else(no_room)?;
            count.spent = count.spent.checked_add(value.spent).ok_or_else(no_room)?;
            let k = RowKey::new(budget::FACT, bytes);
            checks = checks.expect(k, Expected::Version(row.version()));
        }
    }
    Ok((count, checks))
}
