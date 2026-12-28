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
    if r.word == words::PAYER_MUST_BE_ASKED {
        return unavailable();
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
    pub(super) fn check_price(&self, now: Moment) -> Result<(), Refusal> {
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
    pub(super) fn includes_scope(&self, scope: &Scope, other: &Quote) -> bool {
        self.includes(scope, other)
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

    // Only Work travels. Its running status can justify suspending a
    // remote try, never issuing a lease without the local try record.
    fn refusal_try(&self, view: &dyn View, call: CallId) -> Result<Batch, Refusal> {
        let HeldFor::Try { work, try_id } = self.request.hold.held_for else {
            return self.live_try(view, call);
        };
        let work = core_run::WorkId(work);
        let try_key = core_run::try_key(core_run::TryId(try_id));
        if view.get(&try_key).is_some() {
            return self.live_try(view, call);
        }
        let row = core_run::read_work(view, work).ok_or_else(unavailable)?;
        let latest = row.latest().ok_or_else(unavailable)?;
        if latest.id.0 != try_id || row.started_under().act != call.0 {
            return Err(conflict());
        }
        if latest.machine == self.request.issuer || latest.state != core_run::TryState::Running {
            return Err(unavailable());
        }
        Ok(budget::pin(view, core_run::work_key(work)).expect(try_key, Expected::Absent))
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

pub(super) fn meters_in(view: &dyn View, q: &Quote, payer: Id) -> Result<Vec<Meter>, Refusal> {
    meters(view, q, payer)
}

fn meters(view: &dyn View, q: &Quote, payer: Id) -> Result<Vec<Meter>, Refusal> {
    let mut same = Vec::new();
    for (_, row) in view.scan(&TABLE, b"e") {
        let m: Meter = row.read_in_form().map_err(|_| unavailable())?;
        if m.admission.lease.line == q.request.hold.line && m.quote.provider != q.provider {
            return Err(unavailable());
        }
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
        m.terminal().is_none() && m.quote.slots().is_some() && m.quote.account == q.account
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
    pub(super) fn blocks_quote(&self, q: &Quote) -> bool {
        self.blocks(q)
    }
    fn blocks(&self, q: &Quote) -> bool {
        self.suspended()
            && (self.quote.account == q.account
                || self.quote.person == q.person
                || self
                    .quote
                    .restrictions
                    .iter()
                    .any(|r| self.quote.includes(&r.scope, q)))
    }
    // A capped settlement and its adjustment are two separately durable legs.
    pub(super) fn spent(&self) -> Option<u64> {
        if let Some(d) = &self.dispute
            && d.adjustment.is_some()
        {
            return Some(d.reported);
        }
        self.terminal().map(|h| h.charged)
    }
    pub(super) fn live(&self, gate: &Gate, view: &dyn View, now: Moment) -> Result<(), Refusal> {
        self.current(view)?;
        if self.imported() {
            return Err(conflict());
        }
        crate::switch::dispatches(gate, view, Some(self.admission.lease.hold), now)?;
        let q = &self.quote;
        if now < self.reserved
            || matches!(q.mode, Mode::Turn { until, .. } if now >= until)
            || self.absolute_end.is_some_and(|end| now >= end)
        {
            return Err(unavailable());
        }
        if let Some((ref rk, rev)) = self.price_bound
            && view.get(rk).is_none_or(|row| row.version() != rev)
        {
            return Err(unavailable());
        }
        let line = q.line(gate, view)?;
        if line.payer != self.payer {
            return Err(unavailable());
        }
        q.live_try(view, self.call)?;
        let source = stored(view, &self.admission.receipt)?;
        still_authorized(gate, &source.under, now)?;
        if !self.bound_row_stands(view) {
            return Err(unavailable());
        }
        if let Some(ref verb_name) = self.authorizer_verb {
            let read = gate.read_state(Times {
                recording: now,
                authority: now,
            });
            let person = core_people::PersonId(q.person);
            if !read.folded.people.is_in(&person) {
                return Err(unavailable());
            }
            let Some(verb_row) = gate.verbs.get(verb_name) else {
                return Err(unavailable());
            };
            let holder = core_decls::grant::Holder::person(person);
            let actor = judge::ProvedActor::Carried {
                outer: self.call,
                first: holder,
                chain: vec![holder],
                owner_grade: false,
                sign_in_alone: false,
            };
            let auth_power = judge::judge_power_under(
                &read,
                &verb_row.entry.decl,
                &verb_row.entry.decl.power,
                core_grant::Reach::At(self.place),
                &actor,
                None,
                &self.place,
            )
            .map_err(|_| unavailable())?;
            let permission = judge::payer_permission(&read, q.person, &auth_power);
            let caller = judge::payer_caller(q.person, &permission, &auth_power);
            match core_line::judge_payer(&caller, &line) {
                core_line::PayerVerdict::AskPayer { .. } => return Err(unavailable()),
                core_line::PayerVerdict::OwnLine { maximum }
                | core_line::PayerVerdict::Granted { maximum } => {
                    if maximum.is_some_and(|limit| limit < q.request.hold.amount) {
                        return Err(no_room());
                    }
                }
            }
        }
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
        core_setting::slot_of_row_key(&r.row)
            .or_else(|| core_setting::pin_of_row_key(&r.row))
            .map(|s| s.place),
        Some(core_setting::SettingPlace::Item(id)) if id != line.0
    )
}

pub(super) fn retained_in(view: &dyn View, q: &Quote, previous: &Quote) -> bool {
    retained(view, q, previous)
}

fn retained(view: &dyn View, q: &Quote, previous: &Quote) -> bool {
    previous
        .restrictions
        .iter()
        .filter(|r| !is_other_line_setting(r, q.request.hold.line))
        .filter(|r| previous.includes(&r.scope, q))
        .all(|old| {
            q.restrictions.iter().any(|r| {
                r.scope == old.scope
                    && ((r.row == old.row && (r.version != old.version || r.cap <= old.cap))
                        || (r.row.table == old.row.table
                            && r.row != old.row
                            && period::supersedes(view, &old.row, &r.row)))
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
    // Recheck at use: the issuer may have suspended this scope since reservation.
    if all.iter().any(|m| m.blocks(q)) {
        return Err(no_room());
    }
    if !all.iter().all(|m| retained(view, q, &m.quote)) {
        return Err(unavailable());
    }
    let id = q.request.hold.line;
    let draw = if adding { q.request.hold.amount } else { 0 };
    let cap = budget::limit_in(gate, view, line)?;
    let mut room = budget::Room::on_line(view, line, cap, draw).map_err(hold_error)?;
    let mut checks = budget::pin(view, periods_key(id));
    for m in &all {
        checks = checks.and(budget::pin(view, key(b'e', m.quote.effect)));
    }
    let mut window_seen: Option<RowKey> = None;
    for r in &q.restrictions {
        if !q.includes(&r.scope, q) || view.get(&r.row).is_none_or(|v| v.version() != r.version) {
            return Err(unavailable());
        }
        // What was reserved under a signed limit is not used once a newer revision of that document stands.
        if !adding && replaced(view, &r.row) {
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

fn replaced(view: &dyn View, row: &RowKey) -> bool {
    row.table != core_setting::TABLE_VALUE
        && view
            .scan(&row.table, &[])
            .into_iter()
            .any(|(key, _)| period::supersedes(view, row, &RowKey::new(row.table.clone(), key)))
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
    let (count, pinned) = window_count(view, line.line, period, interval, &win.provider)?;
    Ok((period, count, checks.and(pinned)))
}

fn require_window(
    gate: &Gate,
    view: &dyn View,
    id: LineId,
    seen: Option<&RowKey>,
) -> Result<(), Refusal> {
    require_window_in_keys(&gate.tables.keys, view, id, seen)
}

pub(super) fn require_window_in_keys(
    keys: &core_setting::KeyTable,
    view: &dyn View,
    id: LineId,
    seen: Option<&RowKey>,
) -> Result<(), Refusal> {
    if bound_window_in_keys(keys, view, id)?.as_ref() != seen {
        return Err(unavailable());
    }
    if view.get(&periods_key(id)).is_some() && seen.is_none() {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) fn scoped_used(all: &[Meter], q: &Quote, scope: &Scope) -> Result<LineCount, Refusal> {
    scoped(all, q, scope)
}

fn scoped(all: &[Meter], q: &Quote, scope: &Scope) -> Result<LineCount, Refusal> {
    let mut count = LineCount::default();
    for m in all.iter().filter(|m| q.includes(scope, &m.quote)) {
        if let Some(amount) = m.spent() {
            count.spent = count.spent.checked_add(amount).ok_or_else(no_room)?;
        } else {
            let amount = m.quote.request.hold.amount;
            count.held = count.held.checked_add(amount).ok_or_else(no_room)?;
        }
    }
    Ok(count)
}

/// Read-only room check for `probe_shortage`: evaluates price and policy bounds without inspecting
/// the global `budget.fact` refusal fence (`refused_effect(q.effect)`), which `probe_shortage`
/// checks with pack, place, and beneficiary ownership scoping.
pub(super) fn probe_room(
    view: &dyn View,
    q: &Quote,
    gate: &Gate,
    line: &LineRow,
    times: Times,
) -> Result<budget::Room, Refusal> {
    q.check_price(times.authority)?;
    let (_, room) = policy(view, q, gate, line, true, times.authority)?;
    Ok(room)
}

pub(super) fn reservation_at(
    view: &dyn View,
    q: &Quote,
    gate: &Gate,
    line: &LineRow,
    call: CallId,
    times: Times,
    price_at: Moment,
) -> Result<(Batch, budget::Room), Refusal> {
    q.check_price(price_at)?;
    let fence = refused_effect(q.effect);
    if view.get(&budget::blocked_key(call)).is_some() || view.get(&fence).is_some() {
        return Err(conflict());
    }
    let (checks, room) = policy(view, q, gate, line, true, times.authority)?;
    let live = if room.short() {
        q.refusal_try(view, call)?
    } else {
        q.live_try(view, call)?
    };
    Ok((live.and(checks).expect(fence, Expected::Absent), room))
}

pub(super) fn refused_effect(effect: Id) -> RowKey {
    budget::key(budget::FACT, b'x', &effect.to_stored())
}

pub(super) fn suspend(gate: &Gate, q: &Quote, times: Times) -> Result<Batch, Refusal> {
    let view = gate.store.snapshot();
    let h = &q.request.hold;
    let line = q.line(gate, &view)?;
    let mut batch = Batch::new().put(Draft::of(
        refused_effect(q.effect),
        budget::FACT,
        line.place,
        &(line.line, &h.held_for),
    ));
    if let HeldFor::Try { work, try_id } = h.held_for {
        let work = core_run::WorkId(work);
        let row = core_run::read_work(&view, work).ok_or_else(unavailable)?;
        let latest = row.latest().ok_or_else(unavailable)?;
        if latest.id.0 != try_id || row.open_try() != Some(latest.id) {
            return Err(conflict());
        }
        if latest.state == core_run::TryState::Running {
            let here = crate::open::run_here(gate, times);
            batch = batch.and(budget::suspend_try(&view, &here, work, latest, q.person)?);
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

pub(crate) fn window_keys(gate: &Gate) -> impl Iterator<Item = &Name> {
    window_keys_in(&gate.tables.keys)
}

fn window_keys_in(keys: &core_setting::KeyTable) -> impl Iterator<Item = &Name> {
    use core_decls::setting::{PlaceKind, Sync, ValueType};
    keys.iter()
        .filter(|d| {
            d.name != core_line::KEY_CAP
                && d.value_type == ValueType::Map
                && d.sync == Sync::Vault
                && d.admits(PlaceKind::Item)
        })
        .map(|d| &d.name)
}

fn risky_in_keys(
    keys: &core_setting::KeyTable,
    view: &dyn View,
    name: &Name,
) -> Result<bool, Refusal> {
    use core_decls::setting::SetBy;
    // Settings normally reads a corrupt mark as Risky. That default is not
    // proof that this source was subject to an Owner's signature.
    if let Some(row) = view.get(&core_setting::mark_row_key(name)) {
        let mark: core_setting::MarkRow = row.read_in_form().map_err(|_| unavailable())?;
        if &mark.key != name {
            return Err(unavailable());
        }
    }
    let mark = core_setting::mark_in_force(view, keys, name)?;
    if mark != SetBy::Risky && keys.require(name)?.set_by == SetBy::Risky {
        return Err(unavailable());
    }
    Ok(mark == SetBy::Risky)
}

// The key is opaque. Recognise the source by its schema, not just the
// declaration's risk class. Value types and standing are checked on use.
pub(crate) fn bound_window(
    gate: &Gate,
    view: &dyn View,
    line: LineId,
) -> Result<Option<RowKey>, Refusal> {
    bound_window_in_keys(&gate.tables.keys, view, line)
}

fn bound_window_in_keys(
    keys: &core_setting::KeyTable,
    view: &dyn View,
    line: LineId,
) -> Result<Option<RowKey>, Refusal> {
    use core_decls::setting::Value;
    use core_setting::{RowValue, SettingPlace, SlotStanding, ValueRow};
    let place = SettingPlace::Item(line.0);
    let mut bound = None;
    for name in window_keys_in(keys) {
        let pin_rk = core_setting::pin_value_row_key(name, &place);
        let rk = if let Some(row) = view.get(&pin_rk) {
            let source: ValueRow = row.read().ok_or_else(unavailable)?;
            if source.key != *name || source.place != place {
                return Err(unavailable());
            }
            if source.standing == SlotStanding::Settled
                && let RowValue::Set(Value::Map(map)) = source.value
            {
                let fields = ["from", "until", "cap", "provider"];
                if !fields.iter().all(|k| map.contains_key(*k)) {
                    continue;
                }
            }
            pin_rk
        } else {
            let val_rk = core_setting::value_row_key(name, &place);
            let Some(row) = view.get(&val_rk) else {
                continue;
            };
            let source: ValueRow = row.read().ok_or_else(unavailable)?;
            if let RowValue::Set(Value::Map(map)) = source.value {
                let fields = ["from", "until", "cap", "provider"];
                if !fields.iter().all(|k| map.contains_key(*k)) {
                    continue;
                }
            }
            val_rk
        };
        if risky_in_keys(keys, view, name)? && bound.replace(rk).is_some() {
            return Err(unavailable());
        }
    }
    Ok(bound)
}

pub(crate) fn parse_window(
    gate: &Gate,
    view: &dyn View,
    line: LineId,
    row_key: &RowKey,
) -> Result<SignedWindow, Refusal> {
    parse_window_in_keys(&gate.tables.keys, view, line, row_key)
}

pub(super) fn window_used_in_keys(
    keys: &core_setting::KeyTable,
    view: &dyn View,
    line: LineId,
    r: &Restriction,
    provider: &str,
    now: Moment,
) -> Result<LineCount, Refusal> {
    if r.scope != Scope::Provider {
        return Err(unavailable());
    }
    let win = parse_window_in_keys(keys, view, line, &r.row)?;
    if now < win.from || now >= win.until || win.cap != r.cap || win.provider != provider {
        return Err(unavailable());
    }
    let interval = (win.from, win.until);
    let Some(period) = lookup_period(view, line, interval)? else {
        let (count, _) = projected(
            view,
            line,
            interval,
            &win.provider,
            &std::collections::BTreeSet::new(),
        )?;
        return Ok(count);
    };
    let (count, _) = window_count(view, line, period, interval, &win.provider)?;
    Ok(count)
}

fn parse_window_in_keys(
    keys: &core_setting::KeyTable,
    view: &dyn View,
    line: LineId,
    row_key: &RowKey,
) -> Result<SignedWindow, Refusal> {
    use core_decls::setting::{Sync, Value, ValueType};
    if row_key.table != core_setting::TABLE_VALUE {
        return Err(unavailable());
    }
    let slot = core_setting::slot_of_row_key(row_key)
        .or_else(|| core_setting::pin_of_row_key(row_key))
        .ok_or_else(unavailable)?;
    if slot.key == core_line::KEY_CAP || slot.place != core_setting::SettingPlace::Item(line.0) {
        return Err(unavailable());
    }
    let decl = keys.get(&slot.key).ok_or_else(unavailable)?;
    if decl.sync != Sync::Vault
        || decl.value_type != ValueType::Map
        || !risky_in_keys(keys, view, &slot.key)?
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
    line: &LineRow,
    now: Moment,
) -> Result<Option<(u64, Batch)>, Refusal> {
    let Some(rk) = bound_window(gate, view, line.line)? else {
        let plain = view.get(&periods_key(line.line)).is_none();
        return Ok(plain.then(|| (0, Batch::new())));
    };
    let win = parse_window(gate, view, line.line, &rk)?;
    if now < win.from || now >= win.until {
        return Ok(None);
    }
    intern(view, line, (win.from, win.until)).map(Some)
}

// Window amounts travel with Line, unlike the local execution journal. A late
// close changes only its original entry, even after a renewal or issuer change.
#[derive(Serialize, Deserialize)]
struct Exposure {
    period: u64,
    provider: String,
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
        provider: m.quote.provider.clone(),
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
    value.spent = m.spent().ok_or_else(conflict)?;
    if m.attested.as_ref().is_some_and(|a| !a.shares.is_empty()) {
        let line = m.admission.lease.line;
        let booked = interval_of(view, line, value.period)?.ok_or_else(unavailable)?;
        value.spent = m.within(booked).spent;
    }
    Ok(budget::pin(view, k.clone()).put(Draft::of(k, budget::FACT, row.place, &value)))
}

fn interval_of(
    view: &dyn View,
    line: LineId,
    period: u64,
) -> Result<Option<(Moment, Moment)>, Refusal> {
    let Some(row) = view.get(&periods_key(line)) else {
        return Ok(None);
    };
    let periods: Vec<(Moment, Moment)> = row.read().ok_or_else(unavailable)?;
    let at = usize::try_from(period.saturating_sub(1)).map_err(|_| unavailable())?;
    Ok(periods.get(at).copied())
}

/// On a line under a switch: what the operations that are not booked in this interval take of it.
/// An operation is counted once for the interval, whichever of the two tells it.
fn projected(
    view: &dyn View,
    line: LineId,
    interval: (Moment, Moment),
    provider: &str,
    booked: &std::collections::BTreeSet<Id>,
) -> Result<(LineCount, Batch), Refusal> {
    let mut count = LineCount::default();
    let mut checks = Batch::new();
    if core_line::read_book(view, &line)?.is_none() {
        return Ok((count, checks));
    }
    for (bytes, row) in view.scan(&TABLE, b"e") {
        let m: Meter = row.read_in_form().map_err(|_| unavailable())?;
        let lease = &m.admission.lease;
        if lease.line != line || m.quote.provider != provider || booked.contains(&lease.effect) {
            continue;
        }
        let took = m.within(interval);
        count.held = count.held.checked_add(took.held).ok_or_else(no_room)?;
        count.spent = count.spent.checked_add(took.spent).ok_or_else(no_room)?;
        checks = checks.expect(RowKey::new(TABLE, bytes), Expected::Version(row.version()));
    }
    Ok((count, checks))
}

pub(crate) fn window_count(
    view: &dyn View,
    id: LineId,
    period: u64,
    interval: (Moment, Moment),
    provider: &str,
) -> Result<(LineCount, Batch), Refusal> {
    let prefix = budget::key(budget::FACT, b'e', &id.0.to_stored());
    let mut booked = std::collections::BTreeSet::new();
    let mut count = LineCount::default();
    let mut checks = Batch::new();
    for (bytes, row) in view.scan(&budget::FACT, &prefix.key) {
        let value: Exposure = row.read().ok_or_else(unavailable)?;
        if value.period == period && value.provider == provider {
            booked.extend(Id::from_stored(&bytes[prefix.key.len()..]));
            count.held = count.held.checked_add(value.held).ok_or_else(no_room)?;
            count.spent = count.spent.checked_add(value.spent).ok_or_else(no_room)?;
            let k = RowKey::new(budget::FACT, bytes);
            checks = checks.expect(k, Expected::Version(row.version()));
        }
    }
    let (more, pinned) = projected(view, id, interval, provider, &booked)?;
    count.held = count.held.checked_add(more.held).ok_or_else(no_room)?;
    count.spent = count.spent.checked_add(more.spent).ok_or_else(no_room)?;
    Ok((count, checks.and(pinned)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::store::{Batch, Change, Stamp};
    use core_setting::{CompareRule, KeyDecl, KeyTable, PlaceKind, SetBy, Value};
    use core_store::Store;

    fn land(write: &mut core_store::WriteHandle, batch: Batch, when: u64) {
        let who = Id::of(core_base::Purpose::new("test.window"), &[b"owner"]);
        let stamp = Stamp {
            who,
            when: Moment(when),
            basis: who,
            machine: who,
        };
        write.apply(Change::from_batch(batch, &stamp)).unwrap();
    }

    // A window whose mark stands at normal is not the owner's signed window.
    #[test]
    fn a_window_whose_mark_was_moved_to_normal_never_parses_as_signed() {
        let key = Name::new("test.window");
        let decl = KeyDecl::new(
            key.clone(),
            Value::Map(Default::default()),
            Value::Map(Default::default()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Item])
        .risky();
        let keys = KeyTable::build([(key.clone(), decl)]).unwrap();
        let line = LineId(Id::of(core_base::Purpose::new("test.line"), &[b"line"]));
        let place = core_setting::SettingPlace::Item(line.0);
        let (store, mut write) = Store::open_in_memory();
        land(&mut write, core_setting::first_commit(&keys), 1);
        let mut map = std::collections::BTreeMap::new();
        map.insert("from".to_string(), Value::Int(100));
        map.insert("until".to_string(), Value::Int(200));
        map.insert("cap".to_string(), Value::Int(5));
        map.insert("provider".to_string(), Value::Text("recording".into()));
        land(
            &mut write,
            core_setting::set(&store.snapshot(), &keys, &key, place, Value::Map(map)).unwrap(),
            2,
        );
        let row_key = core_setting::value_row_key(&key, &place);
        let signed = parse_window_in_keys(&keys, &store.snapshot(), line, &row_key).unwrap();
        assert_eq!(signed.cap, 5, "under the risky mark the window parses");
        let caller = core_setting::Caller {
            is_owner: true,
            owner_grants: &[],
        };
        land(
            &mut write,
            core_setting::move_mark(&store.snapshot(), &keys, &key, SetBy::Normal, &caller)
                .unwrap(),
            3,
        );
        assert!(
            parse_window_in_keys(&keys, &store.snapshot(), line, &row_key).is_err(),
            "moved to normal, the same row never parses as signed"
        );
    }

    #[test]
    fn bound_window_discovers_pin_only_window_and_refuses_omission() {
        use core_decls::setting::ChangeSigner;
        use core_setting::{RowValue, SettingPlace, SlotStanding, ValueRow};

        let key1 = Name::new("test.window");
        let key2 = Name::new("test.window_two");
        let decl = |name: &Name| {
            KeyDecl::new(
                name.clone(),
                Value::Map(Default::default()),
                Value::Map(Default::default()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Item])
            .risky()
        };
        let keys =
            KeyTable::build([(key1.clone(), decl(&key1)), (key2.clone(), decl(&key2))]).unwrap();
        let line = LineId(Id::of(core_base::Purpose::new("test.line"), &[b"pin-line"]));
        let place = SettingPlace::Item(line.0);
        let window_map = |cap: i64| {
            let mut map = std::collections::BTreeMap::new();
            map.insert("from".to_string(), Value::Int(100));
            map.insert("until".to_string(), Value::Int(200));
            map.insert("cap".to_string(), Value::Int(cap));
            map.insert("provider".to_string(), Value::Text("recording".into()));
            Value::Map(map)
        };

        // 1. Pin-only window row is discovered, accepted when cited, refused when omitted.
        let (store, mut write) = Store::open_in_memory();
        land(&mut write, core_setting::first_commit(&keys), 1);
        land(
            &mut write,
            core_setting::pin_as(
                &store.snapshot(),
                &keys,
                &key1,
                place,
                window_map(7),
                ChangeSigner::Owner,
                None,
            )
            .unwrap(),
            2,
        );
        let pin_rk = core_setting::pin_value_row_key(&key1, &place);
        let val_rk = core_setting::value_row_key(&key1, &place);
        let snap = store.snapshot();
        assert!(snap.get(&val_rk).is_none());
        assert_eq!(
            bound_window_in_keys(&keys, &snap, line).unwrap(),
            Some(pin_rk.clone())
        );
        require_window_in_keys(&keys, &snap, line, Some(&pin_rk)).unwrap();
        assert_eq!(
            require_window_in_keys(&keys, &snap, line, None)
                .unwrap_err()
                .word,
            unavailable().word
        );
        assert_eq!(
            parse_window_in_keys(&keys, &snap, line, &pin_rk)
                .unwrap()
                .cap,
            7
        );

        // 2. Pin overrides Value on the same key without false duplicate-window refusal.
        land(
            &mut write,
            core_setting::set(&store.snapshot(), &keys, &key1, place, window_map(3)).unwrap(),
            3,
        );
        let snap = store.snapshot();
        assert_eq!(
            bound_window_in_keys(&keys, &snap, line).unwrap(),
            Some(pin_rk.clone())
        );
        assert_eq!(
            parse_window_in_keys(&keys, &snap, line, &pin_rk)
                .unwrap()
                .cap,
            7
        );

        // Settled non-window Pin map overrides Value so key1 has no active window.
        land(
            &mut write,
            core_setting::pin_as(
                &store.snapshot(),
                &keys,
                &key1,
                place,
                Value::Map(Default::default()),
                ChangeSigner::Owner,
                None,
            )
            .unwrap(),
            4,
        );
        assert_eq!(
            bound_window_in_keys(&keys, &store.snapshot(), line).unwrap(),
            None
        );

        // Restore valid Pin on key1 and add a second distinct risky window key -> refused.
        land(
            &mut write,
            core_setting::pin_as(
                &store.snapshot(),
                &keys,
                &key1,
                place,
                window_map(7),
                ChangeSigner::Owner,
                None,
            )
            .unwrap(),
            5,
        );
        land(
            &mut write,
            core_setting::set(&store.snapshot(), &keys, &key2, place, window_map(9)).unwrap(),
            6,
        );
        assert_eq!(
            bound_window_in_keys(&keys, &store.snapshot(), line)
                .unwrap_err()
                .word,
            unavailable().word
        );

        // 3a. Corrupt raw-bytes Pin-only window row fails closed.
        let (corrupt_store, mut corrupt_write) = Store::open_in_memory();
        land(&mut corrupt_write, core_setting::first_commit(&keys), 1);
        land(
            &mut corrupt_write,
            Batch::new().put(Draft::new(
                pin_rk.clone(),
                core_setting::KIND_VALUE,
                core_setting::store_place(&place),
                b"corrupt-window-pin".to_vec(),
            )),
            2,
        );
        assert_eq!(
            bound_window_in_keys(&keys, &corrupt_store.snapshot(), line)
                .unwrap_err()
                .word,
            unavailable().word
        );
        assert_eq!(
            require_window_in_keys(&keys, &corrupt_store.snapshot(), line, None)
                .unwrap_err()
                .word,
            unavailable().word
        );

        // 3b. Unreadable ValueRow Pin-only window row binds and fails closed on omission or parse.
        let (unreadable_store, mut unreadable_write) = Store::open_in_memory();
        land(&mut unreadable_write, core_setting::first_commit(&keys), 1);
        let unreadable = ValueRow {
            key: key1.clone(),
            place,
            value: RowValue::Unreadable,
            standing: SlotStanding::Unreadable,
        };
        land(
            &mut unreadable_write,
            Batch::new().put(Draft::of(
                pin_rk.clone(),
                core_setting::KIND_VALUE,
                core_setting::store_place(&place),
                &unreadable,
            )),
            2,
        );
        let snap = unreadable_store.snapshot();
        assert_eq!(
            bound_window_in_keys(&keys, &snap, line).unwrap(),
            Some(pin_rk.clone())
        );
        assert_eq!(
            require_window_in_keys(&keys, &snap, line, None)
                .unwrap_err()
                .word,
            unavailable().word
        );
        assert_eq!(
            parse_window_in_keys(&keys, &snap, line, &pin_rk)
                .unwrap_err()
                .word,
            unavailable().word
        );
    }
}
