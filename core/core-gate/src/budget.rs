//! Issuer transitions. Budget facts travel with Line; observations are work for the
//! writer of the receipt, not callbacks from the Store or messages to a notifier.
use crate::{ActHeader, CallId, Gate, ReceiptEnd, ReceiptId, Times, commit, meter};
use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_checkin::{AskId, AskPlan, AskRow, AskTo, Asker, Here, Ladder, ProofKind};
use core_decls::grant::{Holder, HolderKind};
use core_line::{CallerHoldAnswer, Cap, HoldAnswer, HoldRequest, LineCount, LineId, LineRow};
use core_pack_api::body::BudgetHit;
use core_people::{PersonId, PersonKind};
use core_rows::{
    scope::Place,
    store::{Batch, Draft, Expected, Op, RowKey, View, Want},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const FACT: Name = Name::new("gate.budget");
pub(crate) const LOCAL: Name = Name::new("gate.budget_local");
pub(crate) const PURPOSE: Purpose = Purpose::new("gate.budget");
pub(crate) const EVENT: Name = Name::new("host.budget.hit");
const OWED: u8 = b'o';
const TELL: Name = Name::new("budget.tell");

pub(crate) fn key(table: Name, tag: u8, bytes: &[u8]) -> RowKey {
    RowKey::new(table, [&[tag][..], bytes].concat())
}

pub(crate) fn pin(view: &dyn View, k: RowKey) -> Batch {
    let expected = view
        .get(&k)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Batch::new().expect(k, expected)
}

fn fence(gate: &Gate, view: &dyn View, line: LineId) -> Batch {
    use core_setting::{SettingPlace, default_row_key, pin_value_row_key, value_row_key};
    let cap = &core_line::KEY_CAP;
    let cap_place = core_line::cap_place(&line);
    let mut checks = pin(view, core_line::line_key(&line))
        .and(pin(view, value_row_key(cap, &SettingPlace::Vault)))
        .and(pin(view, pin_value_row_key(cap, &SettingPlace::Vault)))
        .and(pin(view, value_row_key(cap, &cap_place)))
        .and(pin(view, pin_value_row_key(cap, &cap_place)))
        .and(pin(view, default_row_key(cap)))
        .and(pin(view, meter::periods_key(line)));
    for name in meter::window_keys(gate) {
        let place = core_setting::SettingPlace::Item(line.0);
        checks = checks
            .and(pin(view, value_row_key(name, &place)))
            .and(pin(view, pin_value_row_key(name, &place)))
            .and(pin(view, core_setting::mark_row_key(name)));
    }
    for (k, v) in view.scan(&core_line::TABLE_COUNT, &line.0.to_stored()) {
        checks = checks.expect(
            RowKey::new(core_line::TABLE_COUNT, k),
            Expected::Version(v.version()),
        );
    }
    checks
}

pub(crate) fn limit_in(gate: &Gate, view: &dyn View, line: &LineRow) -> Result<Cap, Refusal> {
    limit_in_keys(&gate.tables.keys, view, line)
}

pub(crate) fn limit_in_keys(
    keys: &core_setting::KeyTable,
    view: &dyn View,
    line: &LineRow,
) -> Result<Cap, Refusal> {
    use core_setting::{ReadAt, SlotStanding, Source};
    let read =
        core_setting::value_in_force(view, keys, &core_line::KEY_CAP, &ReadAt::item(line.line.0))?;
    if matches!(
        read.source,
        Source::Unreadable(_) | Source::Conflict | Source::DefaultLost
    ) || matches!(
        read.standing,
        SlotStanding::Conflict | SlotStanding::Unreadable
    ) || !matches!(
        read.value,
        core_setting::Value::Absent | core_setting::Value::Int(0..)
    ) {
        return Err(unavailable());
    }
    core_line::cap_in_force(view, keys, line)
}

pub(crate) fn unavailable() -> Refusal {
    Refusal::new(
        Name::new("gate.budget_unavailable"),
        "the issuer cannot verify the budget",
    )
}

#[derive(Clone, Copy)]
pub(crate) struct Room {
    pub period: u64,
    line_cap: Cap,
    draw: u64,
    // The most restrictive amount, in its own population, before the draw.
    pub bound: Option<Bound>,
}

#[derive(Clone, Copy)]
pub(crate) struct Bound {
    pub used: LineCount,
    pub cap: u64,
}
impl Bound {
    pub fn total(self) -> Result<u64, Refusal> {
        self.used
            .held
            .checked_add(self.used.spent)
            .ok_or_else(overflow)
    }
    pub fn left(self) -> i128 {
        i128::from(self.cap) - i128::from(self.used.held) - i128::from(self.used.spent)
    }
}
fn overflow() -> Refusal {
    Refusal::new(core_line::words::COUNT_OVERFLOW, "line total out of range")
}
impl Room {
    pub fn on_line(
        view: &dyn View,
        line: &LineRow,
        line_cap: Cap,
        draw: u64,
    ) -> Result<Self, Refusal> {
        let used = core_line::read_line_count(view, &line.line)?;
        let mut room = Self {
            period: 0,
            line_cap,
            draw,
            bound: None,
        };
        match line_cap {
            Cap::AtMost(cap) => room.include(Bound { used, cap })?,
            Cap::Uncapped => {
                // Uncapped does not mean the issuer can represent an overflowing count.
                used.held
                    .checked_add(used.spent)
                    .and_then(|n| n.checked_add(draw))
                    .ok_or_else(overflow)?;
            }
        }
        Ok(room)
    }

    pub fn include(&mut self, bound: Bound) -> Result<(), Refusal> {
        bound.total()?.checked_add(self.draw).ok_or_else(overflow)?;
        if self.bound.is_none_or(|b| bound.left() <= b.left()) {
            self.bound = Some(bound);
        }
        Ok(())
    }

    pub fn short(&self) -> bool {
        self.bound.is_some_and(|b| b.left() < i128::from(self.draw))
    }
}

pub(crate) enum Draw {
    Held(Batch, core_line::HoldId),
    Exists(core_line::HoldId),
    Blocked(Batch),
}

/// Only Line may judge the payer, issuer, grant maxima, unit, prior take and work.
/// In particular no refusal from a body or a hook ever enters this match.
pub(crate) fn draw(
    gate: &Gate,
    header: &ActHeader,
    caller: &core_line::Caller<'_>,
    request: &HoldRequest,
    room: Option<Room>,
    times: Times,
) -> Result<Draw, Refusal> {
    let view = gate.store.snapshot();
    let line = core_line::read_line(&view, &request.line).ok_or_else(unavailable)?;
    crate::switch::admits(gate, &view, &line, times.authority)?;
    let cap = match room {
        Some(room) => room.line_cap,
        None if meter::bound_window(gate, &view, line.line)?.is_some()
            || view.get(&meter::periods_key(line.line)).is_some() =>
        {
            return Err(unavailable());
        }
        None => limit_in(gate, &view, &line)?,
    };
    let answer = core_line::hold_as(
        &view,
        &crate::effect::this_machine(gate),
        caller,
        request,
        cap,
    );
    let held = match answer {
        Ok(CallerHoldAnswer::Answer(HoldAnswer::Held { batch, hold })) => Some((batch, hold.hold)),
        Ok(CallerHoldAnswer::Answer(HoldAnswer::Exists(h))) => return Ok(Draw::Exists(h.hold)),
        Ok(CallerHoldAnswer::Answer(HoldAnswer::AskIssuer(r))) => {
            return Err(core_line::issuer_unreachable(&r));
        }
        Ok(CallerHoldAnswer::AskPayer(r)) => {
            return Err(crate::judge::payer_must_be_asked(&r.payer, &line.line));
        }
        Err(r) if r.word == core_line::words::OVER_CAP => None,
        Err(r) => return Err(r),
    };
    let room = match room {
        Some(room) => room,
        None => Room::on_line(&view, &line, cap, request.amount)?,
    };
    let checks = fence(gate, &view, line.line);
    let Some(mut bound) = room.bound else {
        let (batch, id) = held.ok_or_else(unavailable)?;
        return Ok(Draw::Held(batch.and(checks), id));
    };
    let blocked = room.short();
    let (end, trigger) = if blocked {
        (ReceiptEnd::Refused, Trigger::Refused)
    } else {
        bound.used.held += request.amount;
        (ReceiptEnd::Applied, Trigger::Hold)
    };
    let receipt = ReceiptId(commit::basis_of_next(gate, &header.call, end));
    let event = Transition {
        line: &line,
        period: room.period,
        bound,
        trigger,
        receipt,
    };
    let batch = checks.and(event.record(gate, header, times)?);
    if blocked {
        let k = blocked_key(header.call);
        let work = match header.origin {
            crate::Origin::Job { work, .. } | crate::Origin::Work { work, .. } => Some(work),
            _ => request.held_for.work(),
        };
        let reason = (line.line, room.period, receipt, work);
        let check = pin(&view, core_line::hold_key(&request.held_for.hold_id()));
        return Ok(Draw::Blocked(
            batch
                .and(check)
                .expect(k.clone(), Expected::Absent)
                .put(Draft::of(k, FACT, line.place, &reason)),
        ));
    }
    let (take, id) = held.ok_or_else(unavailable)?;
    Ok(Draw::Held(take.and(batch), id))
}

pub(crate) fn blocked_key(call: CallId) -> RowKey {
    key(FACT, b'b', &call.0.to_stored())
}
pub(crate) fn refused() -> Refusal {
    Refusal::new(
        core_line::words::OVER_CAP,
        "the draw does not fit the line budget",
    )
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Trigger {
    Hold,
    Refused,
    Charge,
    Tightened,
}

pub(crate) struct Transition<'a> {
    pub line: &'a LineRow,
    pub period: u64,
    pub bound: Bound,
    pub trigger: Trigger,
    pub receipt: ReceiptId,
}

#[derive(Serialize, Deserialize)]
struct Fact {
    snapshot: BudgetHit,
    trigger: Trigger,
    receipt: ReceiptId,
    ask: AskId,
}

impl Transition<'_> {
    pub fn record(&self, gate: &Gate, header: &ActHeader, times: Times) -> Result<Batch, Refusal> {
        let view = gate.store.snapshot();
        let line = self.line.line.0.to_stored().to_vec();
        let place = self.line.place;
        let period = self.period;
        let hit = key(
            FACT,
            b'h',
            &[line.as_slice(), &period.to_be_bytes()].concat(),
        );
        let refused = self.trigger == Trigger::Refused;
        let full = refused || self.bound.total()? >= self.bound.cap;
        let first = full && view.get(&hit).is_none();
        let mut batch = pin(&view, hit.clone());
        if !first && matches!(self.trigger, Trigger::Refused | Trigger::Tightened) {
            return Ok(batch);
        }
        let snapshot = BudgetHit {
            line,
            period,
            held: self.bound.used.held,
            spent: self.bound.used.spent,
            cap: self.bound.cap,
        };
        if first {
            let (ask, opened) = review(gate, header, &hit, place, times)?;
            let fact = Fact {
                snapshot: snapshot.clone(),
                trigger: self.trigger,
                receipt: self.receipt,
                ask,
            };
            let link = review_key(ask);
            batch = batch
                .and(opened)
                .put(Draft::of(hit.clone(), FACT, place, &fact))
                .expect(link.clone(), Expected::Absent)
                .put(Draft::of(link, FACT, place, &hit));
        }
        let read = gate.read_state(times);
        let owed = Observation::capture(&read, header, self.line, self.receipt, snapshot, first);
        if !first && owed.observers.is_empty() {
            return Ok(batch);
        }
        let subject = [&(view.seq() + 1).to_be_bytes()[..], &hit.key].concat();
        let k = key(LOCAL, OWED, &subject);
        Ok(batch
            .expect(k.clone(), Expected::Absent)
            .put(Draft::of(k, LOCAL, place, &owed)))
    }
}

fn review_key(ask: AskId) -> RowKey {
    key(FACT, b'r', &ask.0.to_stored())
}
pub(crate) fn ack_key(ask: AskId) -> RowKey {
    key(FACT, b'a', &ask.0.to_stored())
}
fn identity(hit: &RowKey) -> (Id, Id) {
    (
        Id::of(PURPOSE, &[b"review", &hit.key]),
        Id::of(PURPOSE, &[b"acknowledge", &hit.key]),
    )
}
/// CK-2 permits own proof only for an actual originating owner. The machine
/// fallback cannot self-approve, even if its id coincides with an owner.
pub(crate) fn owner_or_ladder_ask(
    originating: Option<(PersonId, PersonKind)>,
    machine: Id,
    mut owners: Vec<PersonId>,
) -> (PersonId, PersonKind, AskTo, Ladder) {
    use core_checkin::{Rung, RungKind};
    let (person, kind) = originating.unwrap_or((PersonId(machine), PersonKind::Agent));
    let mut rungs = Vec::new();
    let (to, remaining) = if originating.is_some() && owners.contains(&person) {
        rungs.push(Rung {
            kind: RungKind::Owners,
            people: vec![person],
            waits_ms: None,
        });
        owners.retain(|owner| *owner != person);
        (AskTo::OwnProof(person), RungKind::OtherOwners)
    } else {
        (AskTo::Ladder, RungKind::Owners)
    };
    if !owners.is_empty() {
        rungs.push(Rung {
            kind: remaining,
            people: owners,
            waits_ms: None,
        });
    }
    let ladder = Ladder {
        rungs,
        skipped: Vec::new(),
    };
    (person, kind, to, ladder)
}

pub(crate) fn confirm_by_hand(to: AskTo) -> AskPlan {
    required_answer(to, [ProofKind::ConfirmByHand].into(), None, None)
}

pub(crate) fn required_answer(
    to: AskTo,
    proofs: BTreeSet<ProofKind>,
    quorum: Option<u32>,
    window_ms: Option<u64>,
) -> AskPlan {
    use core_checkin::{Mode, ProofWanted, Silence};
    AskPlan {
        to,
        proof: ProofWanted {
            answer: Some(proofs),
            quorum,
            window_ms,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    }
}

/// Budget reviews and unknown sends attribute the ask to the first member
/// in actor/beneficiary order, then any named person, then the retry initiator.
pub(crate) fn owner_review(
    gate: &Gate,
    actor: &Holder,
    for_whom: &Holder,
    again_by: Option<Id>,
    run: Option<Id>,
) -> (Asker, AskPlan, Ladder) {
    let people = &gate.folded.people;
    let actor_id = actor.person_id();
    let beneficiary = for_whom.person_id();
    let originating = [actor_id, beneficiary]
        .into_iter()
        .flatten()
        .find(|id| people.is_in(&PersonId(*id)))
        .or(actor_id)
        .or(beneficiary)
        .or(again_by)
        .map(|id| {
            let person = PersonId(id);
            (person, people.kind(&person).unwrap_or(PersonKind::Agent))
        });
    let (person, kind, to, ladder) =
        owner_or_ladder_ask(originating, gate.machine, gate.folded.owners().to_vec());
    let asker = Asker {
        person,
        kind,
        lineage: BTreeSet::new(),
        run,
        fork: None,
        pack: (actor.kind == HolderKind::Pack).then_some(actor.id),
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    (asker, confirm_by_hand(to), ladder)
}

fn review(
    gate: &Gate,
    header: &ActHeader,
    hit: &RowKey,
    place: Place,
    times: Times,
) -> Result<(AskId, Batch), Refusal> {
    use core_checkin::{Act, classes};
    let (held_act, effect) = identity(hit);
    let act = Act {
        held_act,
        effect,
        class: classes::BILLING,
        reaches: BTreeSet::new(),
        undo: core_checkin::Undo::OneWayOnceSent,
        reach: core_grant::Reach::At(place),
        place,
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let (asker, plan, ladder) = owner_review(gate, &header.actor, &header.for_whom, None, None);
    let here = Here {
        machine: gate.machine,
        copy: gate.copy.storage,
        now: times.authority,
    };
    let (ask, batch) =
        core_checkin::open(&gate.store.snapshot(), &plan, &act, &asker, ladder, &here)?;
    Ok((ask.id, batch))
}

pub(crate) fn review_of(view: &dyn View, id: AskId) -> Result<Option<(RowKey, AskRow)>, Refusal> {
    let Some(link) = view.get(&review_key(id)) else {
        return Ok(None);
    };
    let hit: RowKey = link.read().ok_or_else(unavailable)?;
    let fact: Fact = view
        .get(&hit)
        .and_then(|r| r.read())
        .ok_or_else(unavailable)?;
    let (ask, _) = core_checkin::read_ask(view, id)?;
    if fact.ask != id || identity(&hit) != (ask.act.held_act, ask.act.effect) {
        return Err(unavailable());
    }
    Ok(Some((hit, ask)))
}

pub(crate) fn check_reply(read: &ReadState, cx: &ActContext, input: &[u8]) -> Result<(), Refusal> {
    let (a, _) = crate::core_body::part_b::checkin::decode_answer_args(input)?;
    if review_of(&read.snapshot, a.ask)?.is_none() {
        return Ok(());
    }
    let by = crate::core_body::part_b::person_of(cx)?;
    if !read.folded.owners().contains(&by)
        || matches!(
            a.reply,
            core_checkin::Reply::StopAsking | core_checkin::Reply::ApproveAlways
        )
    {
        return Err(Refusal::new(
            Name::new("gate.budget_review_only"),
            "only an Owner can acknowledge a budget review; it cannot change a standing mode",
        ));
    }
    Ok(())
}

/// Inspect the fold's final projection, including a vault change affecting many lines.
/// Admissions already sampled their winning population; no settlement that merely
/// moves held to spent is an upward step.
fn is_window_slot(gate: &Gate, k: &RowKey) -> Option<LineId> {
    let slot = core_setting::slot_of_row_key(k).or_else(|| core_setting::pin_of_row_key(k))?;
    if slot.key == core_line::KEY_CAP {
        return None;
    }
    let core_setting::SettingPlace::Item(id) = slot.place else {
        return None;
    };
    let decl = gate.tables.keys.get(&slot.key)?;
    (decl.value_type == core_decls::setting::ValueType::Map
        && decl.sync == core_decls::setting::Sync::Vault)
        .then_some(LineId(id))
}

fn relevant(gate: &Gate, k: &RowKey) -> bool {
    k.table == core_line::TABLE_COUNT
        || core_setting::slot_of_row_key(k)
            .or_else(|| core_setting::pin_of_row_key(k))
            .is_some_and(|s| s.key == core_line::KEY_CAP)
        || is_window_slot(gate, k).is_some()
}

fn projection(gate: &Gate, batch: &Batch, arrived: &[Op]) -> Batch {
    let mut rows = Batch::new();
    for op in arrived {
        match op {
            Op::Put { key, row } if relevant(gate, key) => {
                rows = rows.put(Draft::new(
                    key.clone(),
                    row.kind.clone(),
                    row.place,
                    row.body.clone(),
                ))
            }
            Op::Delete { key } if relevant(gate, key) => rows = rows.delete(key.clone()),
            _ => {}
        }
    }
    rows.wants.extend(
        batch
            .wants
            .iter()
            .filter(|w| match w {
                Want::Put(d) => relevant(gate, &d.key),
                Want::Delete(k) => relevant(gate, k),
                _ => false,
            })
            .cloned(),
    );
    rows
}

fn from_draw(batch: &Batch) -> bool {
    batch.wants.iter().any(|w| match w {
        Want::Put(d) if d.kind == LOCAL && d.key.key.first() == Some(&OWED) => true,
        Want::Put(d) if d.kind == core_line::KIND_HOLD => {
            core_rows::form::decode::<core_line::HoldRow>(&d.body)
                .is_ok_and(|h| h.stage == core_line::HoldStage::Held)
        }
        _ => false,
    })
}

fn affected(
    gate: &Gate,
    before: &dyn View,
    rows: &Batch,
) -> (BTreeSet<LineId>, Vec<(LineId, RowKey)>) {
    use core_setting::SettingPlace;
    let mut lines = BTreeSet::new();
    let mut windows = Vec::new();
    let mut all_lines = false;
    for want in &rows.wants {
        let k = match want {
            Want::Put(d) => &d.key,
            Want::Delete(k) => k,
            _ => continue,
        };
        if let Some(id) = is_window_slot(gate, k) {
            windows.push((id, k.clone()));
            continue;
        }
        match core_setting::slot_of_row_key(k)
            .or_else(|| core_setting::pin_of_row_key(k))
            .map(|s| s.place)
        {
            Some(SettingPlace::Vault) => all_lines = true,
            Some(SettingPlace::Item(id)) => {
                lines.insert(LineId(id));
            }
            _ => {
                lines.extend(
                    k.key
                        .split_last_chunk::<8>()
                        .and_then(|(prefix, _)| Id::from_stored(prefix))
                        .map(LineId),
                );
            }
        }
    }
    if all_lines {
        lines.extend(
            before
                .scan(&core_line::TABLE_LINE, b"")
                .into_iter()
                .filter_map(|(k, _)| Id::from_stored(&k).map(LineId)),
        );
    }
    (lines, windows)
}

#[allow(clippy::too_many_arguments)]
fn line_change(
    gate: &Gate,
    before: &dyn View,
    after: &dyn View,
    header: &ActHeader,
    id: LineId,
    receipt: ReceiptId,
    times: Times,
    seen: &mut BTreeSet<(LineId, u64)>,
) -> Result<Batch, Refusal> {
    let Some(line) = core_line::read_line(before, &id).filter(|l| l.issuer.0 == gate.machine)
    else {
        return Ok(Batch::new());
    };
    let Ok(Cap::AtMost(cap)) = limit_in(gate, after, &line) else {
        return Ok(Batch::new());
    };
    let bound = Bound {
        used: core_line::read_line_count(after, &id)?,
        cap,
    };
    let old = Bound {
        used: core_line::read_line_count(before, &id)?,
        cap,
    };
    let lower = match limit_in(gate, before, &line) {
        Ok(Cap::AtMost(n)) => n > cap,
        Ok(Cap::Uncapped) => true,
        Err(_) => false,
    };
    let trigger = if bound.total()? > old.total()? {
        Trigger::Charge
    } else if lower && bound.total()? > 0 && bound.total()? >= cap {
        Trigger::Tightened
    } else {
        return Ok(Batch::new());
    };
    let Some((period, mapping)) = meter::active_period(gate, after, &line, times.authority)? else {
        return Ok(Batch::new());
    };
    if !seen.insert((id, period)) {
        return Ok(Batch::new());
    }
    let event = Transition {
        line: &line,
        period,
        bound,
        trigger,
        receipt,
    };
    Ok(fence(gate, before, id)
        .and(mapping)
        .and(event.record(gate, header, times)?))
}

#[allow(clippy::too_many_arguments)]
fn window_change(
    gate: &Gate,
    before: &dyn View,
    after: &dyn View,
    header: &ActHeader,
    id: LineId,
    rk: &RowKey,
    receipt: ReceiptId,
    times: Times,
    seen: &mut BTreeSet<(LineId, u64)>,
) -> Result<Batch, Refusal> {
    let Some(line) = core_line::read_line(before, &id).filter(|l| l.issuer.0 == gate.machine)
    else {
        return Ok(Batch::new());
    };
    let Ok(win_after) = meter::parse_window(gate, after, id, rk) else {
        return Ok(Batch::new());
    };
    let interval = (win_after.from, win_after.until);
    let Some(period) = meter::lookup_period(before, id, interval)? else {
        return Ok(Batch::new());
    };
    let lower = match meter::parse_window(gate, before, id, rk) {
        Ok(w) if (w.from, w.until) == interval && w.provider == win_after.provider => {
            w.cap > win_after.cap
        }
        _ => true,
    };
    let (used, pinned) = meter::window_count(after, id, period, interval, &win_after.provider)?;
    let bound = Bound {
        used,
        cap: win_after.cap,
    };
    if !lower || bound.total()? == 0 || bound.total()? < bound.cap || !seen.insert((id, period)) {
        return Ok(Batch::new());
    }
    let event = Transition {
        line: &line,
        period,
        bound,
        trigger: Trigger::Tightened,
        receipt,
    };
    Ok(fence(gate, before, id)
        .and(pinned)
        .and(event.record(gate, header, times)?))
}

pub(crate) fn changes(
    gate: &Gate,
    before: &dyn View,
    header: &ActHeader,
    batch: &Batch,
    arrived: &[Op],
    receipt: ReceiptId,
    times: Times,
) -> Result<Batch, Refusal> {
    let rows = projection(gate, batch, arrived);
    if rows.is_empty() || from_draw(batch) {
        return Ok(Batch::new());
    }
    let (lines, windows) = affected(gate, before, &rows);
    let mut after = crate::open::overlay::Overlay::new(before);
    after.take_in(rows);
    let mut out = Batch::new();
    let mut seen = BTreeSet::new();
    for id in lines {
        out = out.and(line_change(
            gate, before, &after, header, id, receipt, times, &mut seen,
        )?);
    }
    for (id, rk) in windows {
        out = out.and(window_change(
            gate, before, &after, header, id, &rk, receipt, times, &mut seen,
        )?);
    }
    Ok(out)
}

use crate::{
    ReadState,
    call::{
        self, HookNote,
        hooks::{self, HookWork},
        work,
    },
    judge,
    tick::CoreCommit,
};
use core_pack_api::{
    ActContext, ActorClass, HookAt, HookOutcome, HookPoint, HostMoment, Phase, Pin,
    body::SettingsInForce,
};
use core_rows::scope::Moment;

#[derive(Serialize, Deserialize)]
struct Observer {
    name: Name,
    pin: Pin,
    settings: Option<SettingsInForce>,
}

#[derive(Serialize, Deserialize)]
struct Observation {
    receipt: ReceiptId,
    call: CallId,
    snapshot: BudgetHit,
    first: bool,
    at: Moment,
    actor: Holder,
    recipient: Holder,
    observers: Vec<Observer>,
}

fn observes(h: &core_pack::HookEntry) -> bool {
    matches!(
        h.decl.at,
        HookAt::Host {
            moment: HostMoment::BudgetHit,
            phase: Phase::After
        }
    )
}

// This preset asks only for the specific power of its core-only tell entry.
// Other observers must actually hold Line's read power at the line, not merely
// declare a host hook or an unrelated work entry.
fn reach(read: &ReadState, owner: &Name, place: Place) -> Result<judge::Power, Refusal> {
    if !read.verbs.runs_here(owner) {
        return Err(unavailable());
    }
    let actor = judge::ProvedActor::Pack(owner.clone());
    let at = core_grant::Reach::At(place);
    let tell = TELL;
    if owner.as_str() == "budget"
        && read
            .tables
            .work
            .get(&tell)
            .is_some_and(|(pack, _)| pack == owner)
    {
        let verb = read.verbs.get(&tell).ok_or_else(unavailable)?;
        if verb.entry.decl.callers != core_pack_api::Callers::CoreOnly {
            return Err(unavailable());
        }
        return judge::judge_power_under(
            read,
            &verb.entry.decl,
            &verb.entry.decl.power,
            at,
            &actor,
            None,
            &place,
        );
    }
    let line_read = crate::core_body::part_b::line::READ;
    let verb = read.verbs.get(&line_read).ok_or_else(unavailable)?;
    judge::judge_power_under(
        read,
        &verb.entry.decl,
        &line_read,
        at.clone(),
        &actor,
        None,
        &place,
    )
    .or_else(|_| {
        judge::judge_power_under(
            read,
            &verb.entry.decl,
            &verb.entry.decl.power,
            at,
            &actor,
            None,
            &place,
        )
    })
}

impl Observation {
    fn capture(
        read: &ReadState,
        header: &ActHeader,
        line: &LineRow,
        receipt: ReceiptId,
        snapshot: BudgetHit,
        first: bool,
    ) -> Self {
        use core_grant::HolderPerson;
        let actor = header.actor;
        let recipient = header.for_whom;
        let class = match actor.as_person().and_then(|p| read.folded.people.kind(&p)) {
            Some(core_people::PersonKind::Agent) => ActorClass::Agent,
            Some(core_people::PersonKind::Human) => ActorClass::Human,
            None => ActorClass::System,
        };
        let observers = read
            .tables
            .hooks
            .iter()
            .filter(|h| observes(h) && hooks::fires_for(&h.decl, class))
            .filter_map(|h| {
                let pin = read.tables.pins.iter().find(|p| p.name == h.owner)?.clone();
                let settings = reach(read, &h.owner, line.place)
                    .and_then(|power| {
                        judge::settings_in_force(
                            read,
                            &h.owner,
                            &power.chain,
                            recipient.person_id(),
                        )
                    })
                    .ok();
                (first || settings.is_some()).then(|| Observer {
                    name: h.decl.name.clone(),
                    pin,
                    settings,
                })
            })
            .collect();
        Self {
            receipt,
            call: header.call,
            snapshot,
            first,
            at: read.times.recording,
            actor,
            recipient,
            observers,
        }
    }

    fn invoke(
        &self,
        gate: &mut Gate,
        read: &ReadState,
        place: Place,
        target: &Observer,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        let owner = &target.pin.name;
        let settings = target.settings.clone().ok_or_else(unavailable)?;
        let hook = read
            .tables
            .hooks
            .iter()
            .find(|h| &h.owner == owner && h.decl.name == target.name && observes(h))
            .ok_or_else(unavailable)?;
        reach(read, owner, place)?;
        let scope = core_scope::ScopeValue::nothing(self.actor.id, read.times.authority);
        let cx = ActContext {
            actor: self.actor,
            for_whom: self.recipient,
            place,
            settings,
            at: self.at,
            act: self.call.0,
            scope: scope.clone(),
        };
        let point = HookPoint {
            verb: EVENT,
            phase: Phase::After,
            args: postcard::to_allocvec(&self.snapshot).map_err(|_| unavailable())?,
            result: None,
        };
        if let Some(code) = read.verbs.sandbox_code(owner) {
            if !self.first {
                return Ok(Vec::new());
            }
            if !read.tables.pins.contains(&target.pin) {
                return Err(unavailable());
            }
            return hooks::run_sandboxed_hook(gate, read, hook, code, &cx, &point);
        }
        let body = hooks::body_here(gate, read, owner)
            .filter(|b| b.pin() == target.pin)
            .ok_or_else(unavailable)?;
        let view = crate::view::NarrowedView::new(
            read,
            crate::view::BodyOf::Pack(owner.clone()),
            crate::view::Reader::Value(scope),
            vec![],
        );
        let outcomes = if self.first {
            body.hook(&target.name, &cx, &view, &point)
        } else {
            body.budget_progress(&target.name, &cx, &view, &point)
        }?;
        if view.served_floor().is_some() {
            return Err(unavailable());
        }
        core_pack_api::check_outcomes(&hook.decl, &outcomes)?;
        Ok(outcomes)
    }

    fn plan(
        &self,
        gate: &mut Gate,
        read: &ReadState,
        place: Place,
        subject: &[u8],
    ) -> (Vec<HookNote>, Vec<HookWork>) {
        let mut notes = Vec::new();
        let mut work = Vec::new();
        if self.observers.is_empty() && self.first {
            notes.push(HookNote::of(&EVENT, "no active observer".into()))
        }
        for target in &self.observers {
            let gate = &mut *gate;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.invoke(gate, read, place, target)
            }));
            let Ok(Ok(outcomes)) = result else {
                notes.push(HookNote::of(
                    &target.name,
                    "budget observer unavailable".into(),
                ));
                continue;
            };
            for outcome in outcomes {
                match outcome {
                    HookOutcome::AddNote(text) | HookOutcome::Annotate(text) => {
                        notes.push(HookNote::of(&target.name, text))
                    }
                    HookOutcome::Enqueue { verb, input } => {
                        let id = Id::of(
                            PURPOSE,
                            &[
                                b"work",
                                &self.receipt.0.to_stored(),
                                subject,
                                &work.len().to_be_bytes(),
                            ],
                        );
                        let piece = core_pack_api::EnqueueWork {
                            kind: verb,
                            key: id.to_stored().to_vec(),
                            bytes: input,
                        };
                        work.push(HookWork {
                            pack: target.pin.name.clone(),
                            hook: target.name.clone(),
                            piece,
                        });
                    }
                    HookOutcome::Continue => {}
                    _ => notes.push(HookNote::of(
                        &target.name,
                        "unsupported budget outcome".into(),
                    )),
                }
            }
        }
        (notes, work)
    }
}

// A worker's try and lease never travel. The issuer can fence the effect
// immediately, but only the executor may drop the lease and record the wait.
#[derive(Serialize, Deserialize)]
struct ParkRequest {
    work: core_run::WorkId,
    at: core_run::TryRef,
    person: Id,
}

fn park_prefix(machine: Id) -> RowKey {
    key(FACT, b's', &machine.to_stored())
}

pub(crate) fn suspend_try(
    view: &dyn View,
    here: &core_run::Here,
    work: core_run::WorkId,
    latest: &core_run::TryStatus,
    person: Id,
) -> Result<Batch, Refusal> {
    let at = core_run::TryRef {
        try_id: latest.id,
        fence: latest.fence,
    };
    if core_run::read_try(view, latest.id).is_some() {
        let wait = core_run::WaitFor::Person(person);
        match core_run::park(view, here, at, wait) {
            Err(r) if r.word == core_run::words::NOT_THE_EXECUTOR => (),
            result => return result,
        }
    }
    if latest.machine == here.machine {
        return Err(unavailable());
    }
    let mut k = park_prefix(latest.machine.0);
    k.key.extend_from_slice(&latest.id.0.to_stored());
    let place = view
        .get(&core_run::work_key(work))
        .ok_or_else(unavailable)?
        .place;
    let request = ParkRequest { work, at, person };
    Ok(Batch::new()
        .expect(k.clone(), Expected::Absent)
        .put(Draft::of(k, FACT, place, &request)))
}

pub(crate) fn park_requests(gate: &Gate) -> Vec<RowKey> {
    gate.store
        .snapshot()
        .scan(&FACT, &park_prefix(gate.machine).key)
        .into_iter()
        .map(|(bytes, _)| RowKey::new(FACT, bytes))
        .collect()
}

pub(crate) fn apply_park(gate: &Gate, k: RowKey, times: Times) -> Result<CoreCommit, Refusal> {
    let view = gate.store.snapshot();
    let row = view.get(&k).ok_or_else(unavailable)?;
    let request: ParkRequest = row.read().ok_or_else(unavailable)?;
    let mut c = CoreCommit::new(gate, Name::new("gate.budget_park"), &k.key);
    c.place = row.place;
    let mut batch = pin(&view, k.clone()).delete(k);
    let tr = core_run::read_try(&view, request.at.try_id).ok_or_else(unavailable)?;
    if tr.work() != request.work || tr.reference() != request.at || tr.machine().0 != gate.machine {
        return Err(unavailable());
    }
    // Never park a successor. A completed or already parked try has no slot to release.
    if tr.state() == core_run::TryState::Running {
        let here = crate::open::run_here(gate, times);
        let wait = core_run::WaitFor::Person(request.person);
        batch = batch.and(core_run::park(&view, &here, request.at, wait)?);
    }
    Ok(c.batch(batch))
}

fn pending(view: &dyn View, k: &RowKey) -> Result<bool, Refusal> {
    let Some(prior) = view.get(k) else {
        return Ok(false);
    };
    let waits: Vec<core_run::WorkId> = prior.read().ok_or_else(unavailable)?;
    Ok(waits.into_iter().any(|id| {
        core_run::read_work(view, id)
            .is_some_and(|w| w.kind().name == TELL && w.outcome().is_none())
    }))
}

/// Oldest input per line only. The row version fences both its consumption and
/// all the work it produces. Planning can be repeated, delivery cannot.
pub(crate) fn next(gate: &Gate) -> Result<Vec<RowKey>, Refusal> {
    let view = gate.store.snapshot();
    let mut lines = BTreeSet::new();
    let mut keys = vec![];
    for (bytes, row) in view.scan(&LOCAL, &[OWED]) {
        let sample: Observation = row.read().ok_or_else(unavailable)?;
        let line = sample.snapshot.line;
        if lines.insert(line.clone()) && !pending(&view, &key(LOCAL, b'w', &line))? {
            keys.push(RowKey::new(LOCAL, bytes));
        }
    }
    Ok(keys)
}

pub(crate) fn dispatch(gate: &mut Gate, k: RowKey, times: Times) -> Result<CoreCommit, Refusal> {
    let read = gate.read_state(times);
    let view = &read.snapshot;
    let row = view.get(&k).ok_or_else(unavailable)?;
    let owed: Observation = row.read().ok_or_else(unavailable)?;
    let receipt = commit::read_receipt(view, &owed.receipt).ok_or_else(unavailable)?;
    if receipt.machine != gate.machine
        || receipt.call != owed.call
        || !receipt.changed.contains(&k)
        || row.stamp.basis != owed.receipt.0
    {
        return Err(unavailable());
    }
    let place = row.place;
    let waiting = key(LOCAL, b'w', &owed.snapshot.line);
    let mut c = CoreCommit::new(gate, Name::new("gate.budget_observed"), &k.key);
    c.place = place;
    let (mut notes, work) = owed.plan(gate, &read, place, &k.key);
    let source = work::HookSource {
        place,
        act: owed.call.0,
        actor: owed.actor,
    };
    let allowed = call::pattern_scan_allows(&read);
    let made = work::batch_of_hooks(
        gate,
        &read,
        source,
        &work,
        allowed.as_ref(),
        times,
        &mut notes,
    );
    // Only a pending tell can change the shares seen by the next sample.
    let ids: Vec<_> = work
        .iter()
        .filter(|w| w.piece.kind == TELL && w.pack.as_str() == "budget")
        .map(|w| core_run::pack_work_id(&w.pack, &w.piece.kind, &w.piece.key))
        .collect();
    let mut batch = pin(view, waiting.clone())
        .put(Draft::of(waiting, LOCAL, place, &ids))
        .and(made);
    if !notes.is_empty() {
        // A separate, receipt-scoped measurement: never replace the call's
        // original served set (used again for replay) or its earlier notes.
        let note_key = RowKey::new(
            crate::kinds::TABLE_MEASUREMENT,
            [&owed.receipt.0.to_stored()[..], &owed.snapshot.line].concat(),
        );
        let measurement = call::Measurement {
            call: owed.call,
            verb: EVENT,
            hooks: notes.iter().map(|n| n.scanned(allowed.as_ref())).collect(),
            served: vec![],
        };
        batch = batch
            .expect(note_key.clone(), Expected::Absent)
            .put(Draft::of(
                note_key,
                crate::kinds::KIND_MEASUREMENT,
                place,
                &measurement,
            ));
    }
    Ok(c.batch(
        batch
            .expect(k.clone(), Expected::Version(row.version()))
            .delete(k),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::tests::rooted::{Vault, open_args};
    use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
    use crate::open::{Start, plan_of, vault_place};
    use crate::tick::{TickBudget, land};
    use crate::walk::bench::{at, done, done_as};
    use core_checkin::{AskState, ProofKind, Reply, WORK_NOTICE};
    use core_decls::setting::{ChangeSigner, CompareRule, KeyDecl, PlaceKind, Value};
    use core_line::{KEY_CAP, cap_place};
    use core_rows::store::{Change, Stamp};
    use core_setting::SettingPlace;

    fn unrooted() -> Gate {
        open_args(vec![], vec![])
            .start(Start::NoRootYet)
            .open()
            .unwrap()
    }

    fn post(gate: &mut Gate, batch: Batch, t: Times) {
        let commit = CoreCommit::new(gate, EVENT, &gate.seq().to_le_bytes()).batch(batch);
        land(gate, commit, t).unwrap();
    }

    fn cap(gate: &Gate, line: LineId, n: i64) -> Batch {
        core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &KEY_CAP,
            cap_place(&line),
            Value::Int(n),
        )
        .unwrap()
    }

    fn open_line(gate: &mut Gate, payer: Id, limit: i64, t: Times) -> LineRow {
        let token = Id::of(PURPOSE, &[b"open", &gate.seq().to_le_bytes()]);
        let spec = core_line::LineSpec {
            payer,
            issuer: Some(core_machine::MachineId(gate.machine)),
            place: vault_place(),
            unit: core_line::Unit::new(core_line::UnitClass::Cash, Name::new("test.usd")),
        };
        let here = crate::effect::this_machine(gate);
        let (id, open) = core_line::open_line(&gate.store.snapshot(), &here, &spec, token).unwrap();
        let setup = open.and(cap(gate, id, limit));
        post(gate, setup, t);
        core_line::read_line(&gate.store.snapshot(), &id).unwrap()
    }

    fn capped(limit: i64) -> (Gate, LineRow) {
        let mut gate = unrooted();
        let payer = gate.machine;
        let line = open_line(&mut gate, payer, limit, at(1000));
        (gate, line)
    }

    #[test]
    fn no_owner_reachable_fails_closed_and_retains_fact() {
        let (mut gate, line) = capped(5);
        std::sync::Arc::make_mut(&mut gate.folded).grant = Default::default();
        let charge = core_line::record_charge(
            &gate.store.snapshot(),
            &crate::effect::this_machine(&gate),
            &line.line,
            5,
            gate.machine,
        )
        .unwrap();
        post(&mut gate, charge, at(1000));
        let snap = gate.store.snapshot();
        assert_eq!(snap.scan(&FACT, b"h").len(), 1);
        assert_eq!(snap.scan(&FACT, b"r").len(), 1);
        let (_, row) = snap.scan(&core_checkin::TABLE_ASK, b"").pop().unwrap();
        assert_eq!(row.read::<AskRow>().unwrap().state, AskState::Held);
        assert_eq!(gate.store.markers(&WORK_NOTICE).len(), 1);
        let report = gate.tick(at(1100), TickBudget::default());
        assert!(
            report
                .refused
                .iter()
                .any(|r| r.word.as_str() == "gate.budget_no_owner"),
            "{:?}",
            report.refused
        );
        assert_eq!(gate.store.markers(&WORK_NOTICE).len(), 1);
        assert_eq!(gate.store.snapshot().scan(&FACT, b"h").len(), 1);
    }

    fn pending_draw(
        gate: &Gate,
        line: &LineRow,
        actor: Holder,
        beneficiary: Holder,
        amount: u64,
        room: Option<Room>,
        t: Times,
    ) -> crate::CommitPlan {
        let call = CallId::of(&[b"draw", &line.line.0.to_stored()]);
        let mut plan = plan_of(
            call,
            EVENT,
            actor,
            crate::Origin::Host,
            ReceiptEnd::Applied,
            Batch::new(),
        );
        plan.header.for_whom = beneficiary;
        let caller = core_line::Caller {
            person: actor.id,
            permission: &[(line.line, line.payer)].into(),
            maxima: &Default::default(),
        };
        let request = HoldRequest {
            line: line.line,
            amount,
            unit: line.unit.clone(),
            held_for: core_line::HeldFor::Act(call.0),
        };
        let Draw::Held(batch, _) = draw(gate, &plan.header, &caller, &request, room, t).unwrap()
        else {
            panic!("draw fits the current cap")
        };
        plan.batch = batch;
        plan
    }

    #[test]
    fn a_stale_draw_publishes_no_hit_and_holds_nothing() {
        let (mut gate, line) = capped(9);
        let actor = Holder::machine(gate.machine);
        let plan = pending_draw(&gate, &line, actor, actor, 9, None, at(1000));
        let lower = cap(&gate, line.line, 5);
        post(&mut gate, lower, at(1000));
        let landed = commit::commit_at(&mut gate, plan, at(1000));
        assert!(
            matches!(landed,Err(ref r) if r.word==crate::words::STALE),
            "{landed:?}"
        );
        let after = gate.store.snapshot();
        assert!(after.scan(&FACT, b"h").is_empty());
        assert!(after.scan(&core_checkin::TABLE_ASK, b"").is_empty());
        assert_eq!(
            core_line::read_line_count(&after, &line.line).unwrap().held,
            0
        );
    }

    #[test]
    fn budget_fence_pins_cap_and_window_pin_rows() {
        const WIN: Name = Name::new("gate.trial_window");
        let mut gate = unrooted();
        let mut decl = crate::tables::core_decl().unwrap();
        let empty = Value::Map(Default::default());
        decl.keys.push(
            KeyDecl::new(WIN, empty.clone(), empty, CompareRule::NotComparable)
                .at(&[PlaceKind::Item])
                .risky(),
        );
        gate.tables = std::sync::Arc::new(crate::tables::put_together(&decl, &[]).unwrap());
        let defaults =
            core_setting::keys_new_in_build(&gate.store.snapshot(), &gate.tables.keys).unwrap();
        post(&mut gate, defaults, at(1000));
        let machine = gate.machine;
        let line = open_line(&mut gate, machine, 9, at(1000)).line;
        let policy =
            |gate: &Gate| meter::decision::policy_stamp(gate, &gate.store.snapshot(), Some(line));
        let before = policy(&gate);

        let window = Value::Map(
            [
                ("from".into(), Value::Int(1000)),
                ("until".into(), Value::Int(2000)),
                ("cap".into(), Value::Int(4)),
                ("provider".into(), Value::Text("recording".into())),
            ]
            .into(),
        );
        let pins = [
            (KEY_CAP, SettingPlace::Vault, Value::Int(8)),
            (KEY_CAP, cap_place(&line), Value::Int(6)),
            (WIN, SettingPlace::Item(line.0), window),
        ];
        for (ms, (key, place, value)) in [1001u64, 1003, 1005].into_iter().zip(&pins) {
            let old = policy(&gate);
            let view = gate.store.snapshot();
            let checked = fence(&gate, &view, line);
            let pin = core_setting::pin_as(
                &view,
                &gate.tables.keys,
                key,
                *place,
                value.clone(),
                ChangeSigner::Owner,
                None,
            )
            .unwrap();
            post(&mut gate, pin, at(ms));
            let stamp = Stamp {
                who: machine,
                when: Moment(ms + 1),
                basis: Id::of(PURPOSE, &[&ms.to_le_bytes()]),
                machine,
            };
            let stale = gate
                .writer
                .handle
                .apply(Change::from_batch(checked, &stamp))
                .unwrap_err();
            assert_eq!(
                stale.word,
                core_rows::store::words::STALE,
                "{key} at {place:?}"
            );
            assert_ne!(policy(&gate).1, old.1, "{key} at {place:?}");
        }
        let view = gate.store.snapshot();
        let clear = pins
            .into_iter()
            .fold(Batch::new(), |batch, (key, place, _)| {
                batch.and(
                    core_setting::clear_pin_as(
                        &view,
                        &gate.tables.keys,
                        &key,
                        place,
                        ChangeSigner::Owner,
                        None,
                    )
                    .unwrap(),
                )
            });
        post(&mut gate, clear, at(1007));
        assert_eq!(
            policy(&gate),
            before,
            "clearing all pins restores the exact digest"
        );
    }

    #[test]
    fn checkin_asker_target_budget_review_attributes_originating_person() {
        let mut vault = Vault::open(open_args(vec![], vec![]));
        let owner = vault.owner;
        let agent = vault.device(PersonKind::Agent, "Agent").person;
        let machine = PersonId(vault.gate.machine);
        assert_ne!(agent, machine);
        assert_ne!(owner, machine);
        let o = Holder::person(owner);
        let a = Holder::person(agent);
        let m = Holder::machine(machine.0);
        let unknown = Holder::person(PersonId(Id::of(PURPOSE, &[b"unknown"])));
        for (actor, beneficiary, asker, to) in [
            (a, a, agent, AskTo::Ladder),
            (o, o, owner, AskTo::OwnProof(owner)),
            (a, o, agent, AskTo::Ladder),
            (o, a, owner, AskTo::OwnProof(owner)),
            (m, a, agent, AskTo::Ladder),
            (unknown, o, owner, AskTo::OwnProof(owner)),
            (m, m, machine, AskTo::Ladder),
        ] {
            let t = vault.next_time();
            let line = open_line(&mut vault.gate, owner.0, 5, t);
            let t = vault.next_time();
            let gate = &mut vault.gate;
            let mut room = Room::on_line(&gate.store.snapshot(), &line, Cap::AtMost(5), 5).unwrap();
            room.period = 1;
            let plan = pending_draw(gate, &line, actor, beneficiary, 5, Some(room), t);
            commit::commit_at(gate, plan, t).unwrap();
            let view = gate.store.snapshot();
            let fact = view
                .scan(&FACT, b"h")
                .into_iter()
                .map(|(_, row)| row.read::<Fact>().unwrap())
                .find(|fact| fact.snapshot.line == line.line.0.to_stored())
                .expect("line hit");
            assert_eq!(fact.snapshot.period, 1);
            assert_eq!(fact.snapshot.held, 5);
            let ask = core_checkin::read_ask(&view, fact.ask).unwrap().0;
            assert_eq!(ask.asker, asker);
            assert_eq!(ask.to, to);
            if asker == machine {
                continue;
            }
            let seen: Vec<OpenAskSeen> = done_as(vault.call(OPEN_ASKS, &()));
            let visible = seen
                .iter()
                .find(|item| item.ask == ask.id)
                .expect("owner sees review");
            assert_eq!(visible.asker, asker);
            let reply = AnswerArgs {
                ask: ask.id,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask.act.effect,
            };
            done(vault.call(ANSWER, &reply));
            let (settled, _) =
                core_checkin::read_ask(&vault.gate.store.snapshot(), ask.id).unwrap();
            assert!(settled.settlement.is_some());
        }
    }
}
