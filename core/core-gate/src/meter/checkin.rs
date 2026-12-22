//! Quote-bound Check-in at the Gate boundary (M2 · `seat-yes-is-for-this-quote`).
//!
//! A pending check-in is permission not yet given and reserves NO Line hold.
//! Only a matching, still-live standing permission or the Owner's `checkin.answer`
//! resumes the held act, after revalidating every bound fact and competing for room anew.

use super::*;
use crate::ReadState;
pub use core_gate_read::quote::{
    CeilingError, PURPOSE_QUOTE_ASK_EFFECT, QuoteAskSeen, checked_ceiling, checked_room, fits_room,
    inputs_digest,
};
use core_line::{Cap, LineRow};
use core_pack_api::ActContext;
use core_rows::form;

fn default_unit_divisor() -> u64 {
    1
}

/// Trusted host quote metadata wrapping a [`Quote`] at the Gate check-in boundary.
/// Binds human-facing quote details (purpose, job, offer, expiry, absolute end,
/// price revision, optional price-list row, and tariff rounding parameters) to the
/// exact [`Quote`] and shared Line/restriction caps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedEffect {
    pub quote: Quote,
    pub purpose: String,
    pub job: String,
    pub offer: String,
    pub price_revision: Id,
    /// Optional vault row whose current version must match `price_revision` at hold and resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_row: Option<RowKey>,
    /// Quote and check-in expiry moment (`now < expiry <= absolute_end`).
    pub expiry: Moment,
    /// Absolute end moment of the quoted operation.
    pub absolute_end: Moment,
    /// Optional duration in ms when `ceiling` is derived by rounding up at tariff quanta
    /// (`quote.quantum_ms`), multiplying by `quote.units`, and rounding up by `unit_divisor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tariff_duration_ms: Option<u64>,
    /// Sub-unit divisor for rounding up to whole Line units (`>= 1`).
    #[serde(default = "default_unit_divisor")]
    pub unit_divisor: u64,
}

/// Active quote context carried on [`Gate`] only for the duration of one `call_quoted`
/// or quote-hold resume invocation.
#[derive(Clone)]
pub(crate) struct ActiveQuote {
    pub(crate) call: CallId,
    pub(crate) quoted: QuotedEffect,
    /// True when resuming a pending quote hold via a matching live standing permission
    /// rather than an answered `checkin.answer`.
    pub(crate) by_standing: bool,
}

/// Durable binding record written atomically alongside `HeldAct` and `AskRow` in `gate.meter`
/// under tag `b'q'` (never `b'e'`, so a pending check-in takes zero Line hold and zero exposure).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct QuoteHold {
    pub(crate) held: crate::HeldId,
    pub(crate) act: CallId,
    pub(crate) verb: Name,
    pub(crate) requester: core_decls::grant::Holder,
    pub(crate) grants: Vec<Id>,
    pub(crate) payer: Id,
    pub(crate) place: Place,
    pub(crate) call_place: Place,
    pub(crate) inputs: Id,
    pub(crate) held_at: Moment,
    pub(crate) room_at_hold: Option<u64>,
    pub(crate) quoted: QuotedEffect,
}

fn ceiling_error(err: CeilingError) -> Refusal {
    match err {
        CeilingError::ZeroInput => unavailable(),
        CeilingError::Overflow => no_room(),
    }
}

fn canonical_text(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control)
}

fn non_zero_id(id: Id) -> bool {
    id.as_bytes() != &[0; 32]
}

impl QuotedEffect {
    pub(crate) fn validate(&self, now: Moment, price_at: Moment) -> Result<(), Refusal> {
        if !canonical_text(&self.purpose)
            || !canonical_text(&self.job)
            || !canonical_text(&self.offer)
            || !canonical_text(&self.quote.provider)
            || !canonical_text(&self.quote.account)
            || !non_zero_id(self.price_revision)
            || !non_zero_id(self.quote.effect)
            || self.unit_divisor == 0
            || self.quote.quantum_ms == 0
            || self.quote.units == 0
            || self.quote.request.hold.amount == 0
        {
            return Err(unavailable());
        }
        if now >= self.expiry || now >= self.absolute_end || self.expiry > self.absolute_end {
            return Err(expired_refusal());
        }
        match self.quote.mode {
            Mode::Measured => {
                if let Some(duration_ms) = self.tariff_duration_ms {
                    let expected = checked_ceiling(
                        duration_ms,
                        self.quote.quantum_ms,
                        self.quote.units,
                        self.unit_divisor,
                    )
                    .map_err(ceiling_error)?;
                    if self.quote.request.hold.amount != expected {
                        return Err(unavailable());
                    }
                }
                self.quote.check_price(price_at)?;
            }
            Mode::Job { maximum_ms, .. } => {
                if self.unit_divisor != 1 {
                    return Err(unavailable());
                }
                if let Some(duration_ms) = self.tariff_duration_ms
                    && duration_ms != maximum_ms
                {
                    return Err(unavailable());
                }
                self.quote.check_price(price_at)?;
            }
            Mode::Turn { until, .. } => {
                if self.unit_divisor != 1 {
                    return Err(unavailable());
                }
                if until != self.absolute_end || now >= until || price_at >= until {
                    return Err(expired_refusal());
                }
                self.quote.check_price(price_at)?;
            }
        }
        Ok(())
    }

    pub(crate) fn check_price_row(&self, view: &dyn View) -> Result<Batch, Refusal> {
        let Some(ref rk) = self.price_row else {
            return Ok(Batch::new());
        };
        let row = view.get(rk).ok_or_else(unavailable)?;
        if row.version() != self.price_revision {
            return Err(unavailable());
        }
        Ok(Batch::new().expect(rk.clone(), Expected::Version(self.price_revision)))
    }
}

pub(crate) fn expired_refusal() -> Refusal {
    Refusal::new(
        core_checkin::words::CLOSED,
        "the quote or its check-in has expired",
    )
}

pub(crate) fn quote_hold_key(held: &crate::HeldId) -> RowKey {
    key(b'q', held.0)
}

pub(crate) fn quote_effect_key(effect: Id) -> RowKey {
    key(b'k', effect)
}

pub(crate) fn is_quote_hold(view: &dyn View, held: &crate::HeldId) -> bool {
    view.get(&quote_hold_key(held)).is_some()
}

pub(crate) fn read_quote_hold(
    view: &dyn View,
    held: &crate::HeldId,
) -> Result<Option<(QuoteHold, Id)>, Refusal> {
    view.get(&quote_hold_key(held))
        .map(|row| {
            let qh: QuoteHold = row.read_in_form().map_err(|_| unavailable())?;
            Ok((qh, row.version()))
        })
        .transpose()
}

pub(crate) fn read_quote_effect_holder(
    view: &dyn View,
    effect: Id,
) -> Result<Option<crate::HeldId>, Refusal> {
    pointer(view, &quote_effect_key(effect)).map(|opt| opt.map(crate::HeldId))
}

pub(crate) fn pending_quote_holds(view: &dyn View) -> Vec<QuoteHold> {
    view.scan(&TABLE, b"q")
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<QuoteHold>().ok())
        .collect()
}

/// Cryptographic digest binding every immutable act and quote fact into `AskRow.act.effect`.
pub(crate) fn quote_ask_effect(qh: &QuoteHold) -> Result<Id, Refusal> {
    let bytes = form::encode(&(
        qh.held,
        qh.act,
        &qh.verb,
        qh.requester,
        &qh.grants,
        qh.payer,
        qh.place,
        qh.call_place,
        qh.inputs,
        &qh.quoted,
    ))
    .map_err(|_| unavailable())?;
    Ok(form::pin_of_stored(PURPOSE_QUOTE_ASK_EFFECT, &bytes))
}

pub(crate) fn put_quote_hold(view: &dyn View, qh: &QuoteHold) -> Result<Batch, Refusal> {
    let qk = quote_hold_key(&qh.held);
    let ek = quote_effect_key(qh.quoted.quote.effect);
    let mk = key(b'e', qh.quoted.quote.effect);
    let bk = budget::blocked_key(qh.act);
    let rk = limits::refused_effect(qh.quoted.quote.effect);
    if view.get(&qk).is_some()
        || view.get(&ek).is_some()
        || view.get(&mk).is_some()
        || view.get(&bk).is_some()
        || view.get(&rk).is_some()
    {
        return Err(conflict());
    }
    let draft = Draft::in_form(qk.clone(), TABLE, qh.place, qh).map_err(|_| unavailable())?;
    let link = Draft::of(ek.clone(), TABLE, qh.place, &qh.held.0);
    Ok(Batch::new()
        .expect(qk, Expected::Absent)
        .expect(ek, Expected::Absent)
        .expect(mk, Expected::Absent)
        .expect(bk, Expected::Absent)
        .expect(rk, Expected::Absent)
        .put(draft)
        .put(link))
}

pub(crate) fn release_quote_hold(view: &dyn View, held: &crate::HeldId) -> Batch {
    let qk = quote_hold_key(held);
    let Some(row) = view.get(&qk) else {
        return Batch::new();
    };
    let mut batch = Batch::new()
        .expect(qk.clone(), Expected::Version(row.version()))
        .delete(qk);
    if let Ok(qh) = row.read_in_form::<QuoteHold>() {
        let ek = quote_effect_key(qh.quoted.quote.effect);
        if let Some(link) = view.get(&ek)
            && link.read::<Id>() == Some(held.0)
        {
            batch = batch
                .expect(ek.clone(), Expected::Version(link.version()))
                .delete(ek);
        }
    }
    batch
}

/// True only for a genuine live standing permission (explicit standing/NeverAsk mode row,
/// standing Grant, Owner loosening row, or a direct live Owner acting for themselves).
/// Never treats `Waits::Ask`, `GoBasis::ModelSure`, or a non-owner's default reversible work as
/// standing consent to spend.
fn is_live_owner(read: &ReadState, person: &core_people::PersonId) -> bool {
    read.folded.people.is_in(person) && read.folded.owners().contains(person)
}

fn mode_rows_by_live_owner(
    read: &ReadState,
    rows: &core_checkin::ModeRows,
    ids: &[core_checkin::ModeRowId],
) -> bool {
    rows.unreadable == 0
        && !ids.is_empty()
        && ids.iter().all(|id| {
            rows.rows
                .iter()
                .find(|r| r.id == *id)
                .is_some_and(|r| is_live_owner(read, &r.author.person()))
        })
}

pub(crate) fn is_standing_go(
    wait: &judge::Waits,
    origin: &Origin,
    actor: &judge::ProvedActor,
    read: &ReadState,
) -> bool {
    let rows = core_checkin::read_mode_rows(&read.snapshot);
    if rows.unreadable > 0 {
        return false;
    }
    match wait {
        judge::Waits::Go(core_checkin::GoBasis::StandingRow(id)) => {
            mode_rows_by_live_owner(read, &rows, &[*id])
        }
        judge::Waits::Go(core_checkin::GoBasis::StandingGrant) => true,
        judge::Waits::Go(core_checkin::GoBasis::NeverAskByRow(ids)) => {
            mode_rows_by_live_owner(read, &rows, ids)
        }
        judge::Waits::Go(core_checkin::GoBasis::NeverAsk { bypassed_by }) => {
            if !bypassed_by.is_empty() {
                return mode_rows_by_live_owner(read, &rows, bypassed_by);
            }
            matches!(origin, Origin::Host)
                && matches!(actor, judge::ProvedActor::Person(p) if is_live_owner(read, &p.person))
        }
        _ => false,
    }
}

/// Recompute the expected ask effect for a held quote act on resume. Returns `None` if `held`
/// is not a quote-bound hold, or `Some(Err(..))` if any bound field fails validation.
pub(crate) fn expected_quote_effect_for_held(
    view: &dyn View,
    held: &call::HeldAct,
) -> Option<Result<Id, Refusal>> {
    let row = view.get(&quote_hold_key(&held.id))?;
    let qh: QuoteHold = match row.read_in_form() {
        Ok(qh) => qh,
        Err(_) => return Some(Err(unavailable())),
    };
    if qh.held != held.id
        || qh.act != held.call
        || qh.verb != held.verb
        || qh.call_place != held.place
        || qh.grants != held.under
        || qh.requester != held.actor.thaw().holder()
        || qh.inputs != inputs_digest(&held.input)
    {
        return Some(Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held act no longer matches its bound quote",
        )));
    }
    Some(quote_ask_effect(&qh))
}

/// Build the Owner-facing [`QuoteAskSeen`] preview for `checkin.open_asks`, computing live room
/// across the shared Line and all applicable restrictions on `read.snapshot`.
pub(crate) fn quote_preview(
    read: &ReadState,
    held: &call::HeldAct,
    ask: &core_checkin::AskRow,
) -> Option<QuoteAskSeen> {
    let (qh, _) = read_quote_hold(&read.snapshot, &held.id).ok()??;
    if qh.held != held.id
        || qh.act != held.call
        || qh.verb != held.verb
        || qh.call_place != held.place
        || qh.grants != held.under
        || qh.requester != held.actor.thaw().holder()
        || qh.inputs != inputs_digest(&held.input)
        || held.ask != ask.id
        || quote_ask_effect(&qh).ok() != Some(held.effect)
        || held.effect != ask.act.effect
    {
        return None;
    }
    let room = live_room_for_read(read, &qh);
    Some(QuoteAskSeen {
        purpose: qh.quoted.purpose,
        job: qh.quoted.job,
        payer: qh.payer,
        line: qh.quoted.quote.request.hold.line,
        provider: qh.quoted.quote.provider,
        account: qh.quoted.quote.account,
        offer: qh.quoted.offer,
        ceiling: qh.quoted.quote.request.hold.amount,
        unit: qh.quoted.quote.request.hold.unit,
        expiry: qh.quoted.expiry,
        room,
        act: qh.act,
        requester: qh.requester,
        grants: qh.grants,
        place: qh.place,
        inputs: qh.inputs,
        price_revision: qh.quoted.price_revision,
        absolute_end: qh.quoted.absolute_end,
        quote_effect: qh.quoted.quote.effect,
    })
}

fn live_room_for_read(read: &ReadState, qh: &QuoteHold) -> Option<u64> {
    let view = &read.snapshot;
    let q = &qh.quoted.quote;
    let now = read.times.authority;
    if now >= qh.quoted.expiry || now >= qh.quoted.absolute_end {
        return Some(0);
    }
    let line = match core_line::read_line(view, &q.request.hold.line) {
        Some(l) if l.payer == qh.payer && l.unit == q.request.hold.unit => l,
        _ => return Some(0),
    };
    let line_count = match core_line::read_line_count(view, &line.line) {
        Ok(c) => c,
        Err(_) => return Some(0),
    };
    let cap = match budget::limit_in_keys(&read.tables.keys, view, &line) {
        Ok(c) => c,
        Err(_) => return Some(0),
    };
    let mut best: Option<u64> = match cap {
        Cap::AtMost(c) => Some(checked_room(c, line_count.spent, line_count.held).unwrap_or(0)),
        Cap::Uncapped => None,
    };
    let all = match limits::meters_in(view, q, line.payer) {
        Ok(m) => m,
        Err(_) => return Some(0),
    };
    if all.iter().any(|m| m.blocks_quote(q))
        || !all.iter().all(|m| limits::retained_in(view, q, &m.quote))
    {
        return Some(0);
    }
    let mut window_seen: Option<RowKey> = None;
    for r in &q.restrictions {
        if !q.includes_scope(&r.scope, q)
            || view.get(&r.row).is_none_or(|v| v.version() != r.version)
        {
            return Some(0);
        }
        let used = if r.row.table == core_setting::TABLE_VALUE {
            if window_seen.is_some() {
                return Some(0);
            }
            window_seen = Some(r.row.clone());
            match limits::window_used_in_keys(
                &read.tables.keys,
                view,
                line.line,
                r,
                &q.provider,
                now,
            ) {
                Ok(c) => c,
                Err(_) => return Some(0),
            }
        } else {
            match limits::scoped_used(&all, q, &r.scope) {
                Ok(c) => c,
                Err(_) => return Some(0),
            }
        };
        let left = checked_room(r.cap, used.spent, used.held).unwrap_or(0);
        best = Some(best.map_or(left, |cur| cur.min(left)));
    }
    if limits::require_window_in_keys(&read.tables.keys, view, line.line, window_seen.as_ref())
        .is_err()
    {
        return Some(0);
    }
    best
}

/// Gate-level guard on `checkin.answer` for quote-bound asks:
/// - Only a direct live Owner (never a non-owner, never a nested `Carried` call) may answer.
/// - Only `Reply::ApproveOnce` or `Reply::Deny` is permitted (never `StopAsking` / `ApproveAlways`).
/// - The ask must not be expired (`now < expiry && now < absolute_end`), and `effect` must match
///   the exact bound quote effect digest.
pub(crate) fn check_quote_reply(
    read: &ReadState,
    f: &call::Flight,
    judged: &judge::Judged,
    cx: &ActContext,
    input: &[u8],
) -> Result<(), Refusal> {
    let (a, _) = crate::core_body::part_b::checkin::decode_answer_args(input)?;
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, a.ask) else {
        return Ok(());
    };
    let held_id = crate::HeldId(ask.act.held_act);
    let Some((qh, _)) = read_quote_hold(&read.snapshot, &held_id)? else {
        return Ok(());
    };
    let by = crate::core_body::part_b::person_of(cx)?;
    let direct_owner = matches!(f.origin, Origin::Host)
        && matches!(&judged.actor, judge::ProvedActor::Person(p) if p.person == by)
        && judged.for_whom == core_decls::grant::Holder::person(by)
        && read.folded.people.is_in(&by)
        && read.folded.owners().contains(&by);
    if !direct_owner {
        return Err(Refusal::new(
            Name::new("gate.quote_owner_only"),
            "only a direct live Owner can answer a quote check-in",
        ));
    }
    if matches!(
        a.reply,
        core_checkin::Reply::StopAsking | core_checkin::Reply::ApproveAlways
    ) {
        return Err(Refusal::new(
            Name::new("gate.quote_answer_only"),
            "a yes on a quote check-in authorizes only this exact quote, not a standing mode",
        ));
    }
    if a.effect != ask.act.effect || quote_ask_effect(&qh)? != ask.act.effect {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "this answer is for another quote or effect than the one asked about",
        ));
    }
    if read.times.authority >= qh.quoted.expiry || read.times.authority >= qh.quoted.absolute_end {
        return Err(expired_refusal());
    }
    Ok(())
}

/// Revalidate all quote bindings, authority, Grants, price row, expiry, absolute end, Line, and
/// payer funding permission for a fresh or resumed quote-bound flight.
pub(crate) fn validate_quoted_flight(
    gate: &Gate,
    read: &ReadState,
    f: &call::Flight,
    judged: &judge::Judged,
    quoted: &QuotedEffect,
    by_standing: bool,
    times: Times,
) -> Result<(LineRow, Batch, Moment), Refusal> {
    let view = &read.snapshot;
    if !judged.verb.is_write() {
        return Err(conflict());
    }
    let price_at = if let Some((held, _)) = &f.resumed {
        let (qh, _) = read_quote_hold(view, &held.id)?.ok_or_else(conflict)?;
        if &qh.quoted != quoted
            || qh.held != held.id
            || qh.act != f.call
            || held.call != f.call
            || qh.verb != judged.verb.name
            || held.verb != judged.verb.name
            || qh.place != judged.input.place
            || qh.call_place != held.place
            || held.place != f.place
            || qh.grants != held.under
            || qh.requester != f.actor.holder()
            || held.actor.thaw().holder() != qh.requester
            || qh.inputs != inputs_digest(&f.input)
            || held.input != f.input
        {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the resumed act no longer matches its bound quote",
            ));
        }
        if times.authority < qh.held_at
            || times.authority >= qh.quoted.expiry
            || times.authority >= qh.quoted.absolute_end
        {
            return Err(expired_refusal());
        }
        if quote_ask_effect(&qh)? != held.effect {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the held act's effect digest no longer matches its bound quote",
            ));
        }
        // Revalidate every Grant bound at hold time and current judgement grants: still standing,
        // not lapsed, not paused.
        let current_grants = judged.under();
        limits::still_authorized(gate, &qh.grants, times.authority)?;
        check_grants_not_paused(read, &qh.grants, &judged.power.chain)?;
        limits::still_authorized(gate, &current_grants, times.authority)?;
        check_grants_not_paused(read, &current_grants, &judged.power.chain)?;
        if by_standing {
            // Re-verify on the current read state that a live standing permission still covers it.
            let fresh = call::judge_flight(gate, read, f, true)?;
            if !is_standing_go(&fresh.wait, &f.origin, &f.actor, read)
                || fresh.power.is_proposal_grant()
            {
                return Err(unavailable());
            }
        } else {
            let (ask, _) = core_checkin::read_ask(view, held.ask)?;
            let Some(ref settled) = ask.settlement else {
                return Err(unavailable());
            };
            let approvers_live =
                !settled.by.is_empty() && settled.by.iter().all(|p| is_live_owner(read, p));
            if ask.act.held_act != held.id.0
                || ask.act.effect != held.effect
                || !ask.objections.is_empty()
                || !matches!(
                    ask.state,
                    core_checkin::AskState::Answered | core_checkin::AskState::WindowPassed
                )
                || settled.reply != core_checkin::Reply::ApproveOnce
                || settled.effect != held.effect
                || !approvers_live
                || ask.cutoff.is_some_and(|c| times.authority >= c)
            {
                return Err(unavailable());
            }
        }
        qh.held_at
    } else {
        times.authority
    };
    quoted.validate(times.authority, price_at)?;
    let price_pin = quoted.check_price_row(view)?;
    let line = limits::authorize(gate, view, &quoted.quote, judged)?;
    crate::switch::admits(gate, view, &line, times.authority)?;
    let current_held = f.resumed.as_ref().map(|(h, _)| h.id);
    if pending_quote_holds(view).iter().any(|other| {
        Some(other.held) != current_held
            && other.quoted.quote.request.hold.line == quoted.quote.request.hold.line
            && other.quoted.quote.provider != quoted.quote.provider
    }) {
        return Err(unavailable());
    }
    if let Some((held, _)) = &f.resumed
        && let Some((qh, _)) = read_quote_hold(view, &held.id)?
        && line.payer != qh.payer
    {
        return Err(unavailable());
    }
    // Check payer funding permission (funding must be proved!).
    let actor_id = f.actor.holder().id;
    let permission = judge::payer_permission(read, actor_id, &judged.power);
    let caller = judge::payer_caller(actor_id, &permission, &judged.power);
    match core_line::judge_payer(&caller, &line) {
        core_line::PayerVerdict::OwnLine { maximum }
        | core_line::PayerVerdict::Granted { maximum } => {
            if maximum.is_some_and(|limit| limit < quoted.quote.request.hold.amount) {
                return Err(no_room());
            }
        }
        core_line::PayerVerdict::AskPayer { payer } => {
            return Err(judge::payer_must_be_asked(&payer, &line.line));
        }
    }
    Ok((line, price_pin, price_at))
}

fn check_grants_not_paused(
    read: &ReadState,
    grants: &[Id],
    chain: &core_scope::ParentChain,
) -> Result<(), Refusal> {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if read.tables.keys.get(&key).is_none() {
        return Ok(());
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let after = match core_setting::value_in_force(&read.snapshot, &read.tables.keys, &key, &at)?
        .value
        .as_int()
    {
        Some(ms) => core_setting::Value::Int(ms),
        None => core_setting::Value::Absent,
    };
    for id in grants {
        let gid = core_grant::GrantId(*id);
        if let Some((grant, _)) = read.folded.grant.grant(&gid) {
            core_grant::access::paused(
                grant,
                core_grant::access::last_use_of(&read.snapshot, &gid),
                &after,
                &read.folded.people,
                read.times.recording,
            )?;
        }
    }
    Ok(())
}

/// Check room on `read.snapshot` without committing (used on fresh `call_quoted` to separate
/// within-cap consent holds from over-cap refusals).
pub(crate) fn check_quote_room(
    gate: &Gate,
    view: &dyn View,
    quoted: &QuotedEffect,
    line: &LineRow,
    call: CallId,
    times: Times,
    price_at: Moment,
) -> Result<budget::Room, Refusal> {
    let (_, room) = limits::reservation_at(view, &quoted.quote, gate, line, call, times, price_at)?;
    Ok(room)
}

/// Build the shortfall refusal batch (budget hit + suspension + refusal fence, zero Line hold)
/// when a quote-bound draw exceeds room.
#[allow(clippy::too_many_arguments)]
pub(crate) fn block_quoted_shortfall(
    gate: &Gate,
    read: &ReadState,
    f: &call::Flight,
    judged: &judge::Judged,
    quoted: &QuotedEffect,
    line: LineRow,
    price_pin: Batch,
    price_at: Moment,
    times: Times,
) -> Result<(Batch, Refusal), Refusal> {
    let header = f.header(judged.input.place, judged.under());
    let view = &read.snapshot;
    let proposal = Reservation {
        header: &header,
        quote: &quoted.quote,
        line,
        request: f.request,
        explicit_beneficiary: f.for_whom.is_some(),
        intent: None,
        issuer_cap: None,
        nested_payer: None,
        authorizer_verb: None,
        bound_row: None,
        auto_settle: false,
        price_at: Some(price_at),
        extra_checks: price_pin,
        absolute_end: Some(quoted.absolute_end),
        price_bound: quoted
            .price_row
            .clone()
            .map(|rk| (rk, quoted.price_revision)),
        unit_divisor: Some(quoted.unit_divisor),
        book_joined: false,
        mark_started: false,
    };
    match proposal.propose(gate, read, view, judged)? {
        Proposal::Blocked(batch) => {
            let suspend = limits::suspend(gate, &quoted.quote, times)?;
            Ok((batch.and(suspend), no_room()))
        }
        Proposal::Reserved(..) => Err(conflict()),
    }
}

/// Revalidate all bindings and compete for room anew inside `call::write`, returning the
/// reservation batch to join into the act's SINGLE atomic commit (never committing a hold before
/// the body succeeds and the act's own commit lands), or a blocked shortfall batch with zero hold.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_quoted_write(
    gate: &Gate,
    read: &ReadState,
    f: &call::Flight,
    judged: &judge::Judged,
    header: &ActHeader,
    quoted: &QuotedEffect,
    outside_len: usize,
    by_standing: bool,
    times: Times,
) -> Result<Result<(Batch, Option<HoldId>), (Batch, Refusal)>, Refusal> {
    if outside_len > 1 {
        return Err(conflict());
    }
    let (line, price_pin, price_at) =
        validate_quoted_flight(gate, read, f, judged, quoted, by_standing, times)?;
    let view = &read.snapshot;
    let room = check_quote_room(gate, view, quoted, &line, f.call, times, price_at)?;
    if room.short() {
        return block_quoted_shortfall(
            gate, read, f, judged, quoted, line, price_pin, price_at, times,
        )
        .map(Err);
    }
    let intent = (outside_len == 1).then_some(IntentKey {
        call: f.call,
        number: 0,
    });
    let proposal = Reservation {
        header,
        quote: &quoted.quote,
        line,
        request: f.request,
        explicit_beneficiary: f.for_whom.is_some(),
        intent,
        issuer_cap: None,
        nested_payer: None,
        authorizer_verb: None,
        bound_row: None,
        auto_settle: false,
        price_at: Some(price_at),
        extra_checks: price_pin,
        absolute_end: Some(quoted.absolute_end),
        price_bound: quoted
            .price_row
            .clone()
            .map(|rk| (rk, quoted.price_revision)),
        unit_divisor: Some(quoted.unit_divisor),
        book_joined: intent.is_some(),
        mark_started: intent.is_none(),
    };
    match proposal.propose(gate, read, view, judged)? {
        Proposal::Reserved(batch, admission) => {
            Ok(Ok((batch, intent.map(|_| admission.lease.hold))))
        }
        Proposal::Blocked(batch) => {
            let suspend = limits::suspend(gate, &quoted.quote, times)?;
            Ok(Err((batch.and(suspend), no_room())))
        }
    }
}

impl Gate {
    /// Submit a quote-bound metered effect at the Gate check-in boundary:
    /// - If funding is proved, within cap, and covered by a matching live standing permission,
    ///   reserves the Line hold and executes without opening a redundant check-in.
    /// - If funding is proved and within cap, but needs Owner consent, holds the exact effect
    ///   with ONE open Owner check-in carrying full quote details and bindings, reserving ZERO
    ///   Line hold until resumed on exact authority.
    /// - If over cap / short of room, refuses the draw without opening a check-in and without
    ///   taking any hold or sending anything.
    pub fn call_quoted(&mut self, req: CallReq, quoted: &QuotedEffect, times: Times) -> CallAnswer {
        self.call_quoted_asked_at(req, quoted, times, times)
    }

    pub fn call_quoted_asked_at(
        &mut self,
        req: CallReq,
        quoted: &QuotedEffect,
        asked: Times,
        times: Times,
    ) -> CallAnswer {
        if let Err(r) = self.serves() {
            return CallAnswer::Refused {
                refusal: r,
                receipt: None,
            };
        }
        let view = self.store.snapshot();
        let held_id = judge::held_of(req.call);
        match read_quote_hold(&view, &held_id) {
            Ok(Some((qh, _))) => {
                // Repeat of an already-held quote-bound act: must match the exact bound quote.
                if &qh.quoted != quoted {
                    return CallAnswer::Refused {
                        refusal: conflict(),
                        receipt: None,
                    };
                }
                let prev = self.quoted_call.replace(ActiveQuote {
                    call: req.call,
                    quoted: quoted.clone(),
                    by_standing: false,
                });
                let answer = self.call_asked_at(req, asked, times);
                self.quoted_call = prev;
                return answer;
            }
            Ok(None) => {}
            Err(refusal) => {
                return CallAnswer::Refused {
                    refusal,
                    receipt: None,
                };
            }
        }
        match read_quote_effect_holder(&view, quoted.quote.effect) {
            Ok(Some(other)) if other != held_id => {
                return CallAnswer::Refused {
                    refusal: conflict(),
                    receipt: None,
                };
            }
            Ok(_) => {}
            Err(refusal) => {
                return CallAnswer::Refused {
                    refusal,
                    receipt: None,
                };
            }
        }
        match find(&view, quoted.quote.effect) {
            Ok(Some((meter, _))) => {
                let landed = view
                    .get(&RowKey::by_id(crate::kinds::TABLE_CALL, req.call.0))
                    .is_some();
                let expected_price_bound = quoted
                    .price_row
                    .as_ref()
                    .map(|rk| (rk.clone(), quoted.price_revision));
                if !landed
                    || meter.quote != quoted.quote
                    || meter.call != req.call
                    || meter.absolute_end != Some(quoted.absolute_end)
                    || meter.price_bound != expected_price_bound
                    || meter.unit_divisor != Some(quoted.unit_divisor)
                {
                    return CallAnswer::Refused {
                        refusal: conflict(),
                        receipt: None,
                    };
                }
                // Already landed/completed: let normal repeat return the kept end without re-buying.
                let prev_metered = self.metered.replace(quoted.quote.effect);
                let answer = self.call_asked_at(req, asked, times);
                self.metered = prev_metered;
                return answer;
            }
            Ok(None) => {}
            Err(refusal) => {
                return CallAnswer::Refused {
                    refusal,
                    receipt: None,
                };
            }
        }
        if let Err(refusal) = quoted
            .validate(times.authority, times.authority)
            .and_then(|()| quoted.check_price_row(&view).map(|_| ()))
        {
            return CallAnswer::Refused {
                refusal,
                receipt: None,
            };
        }
        drop(view);
        let prev = self.quoted_call.replace(ActiveQuote {
            call: req.call,
            quoted: quoted.clone(),
            by_standing: false,
        });
        let answer = self.call_asked_at(req, asked, times);
        self.quoted_call = prev;
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::Purpose;
    use core_decls::grant::Holder;
    use core_line::{HoldRequest, Unit};
    use proofs_harness::proptest::prelude::*;

    fn sample_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.quote_checkin"), &[tag.as_bytes()])
    }

    fn sample_hold() -> QuoteHold {
        let call = CallId::of(&[b"act-1"]);
        let line = LineId(sample_id("line-1"));
        let unit = Unit::new(UnitClass::Cash, Name::new("usd.cent"));
        QuoteHold {
            held: judge::held_of(call),
            act: call,
            verb: Name::new("bill.buy"),
            requester: Holder::person(sample_id("bob")),
            grants: vec![sample_id("grant-1")],
            payer: sample_id("anne"),
            place: Place::whole_world(sample_id("home")),
            call_place: Place::whole_world(sample_id("home")),
            inputs: inputs_digest(b"input-a"),
            held_at: Moment(1_000),
            room_at_hold: Some(100),
            quoted: QuotedEffect {
                quote: Quote {
                    request: IssuerRequest {
                        issuer: MachineId(sample_id("machine")),
                        generation: 1,
                        hold: HoldRequest {
                            line,
                            amount: 40,
                            unit,
                            held_for: HeldFor::Act(call.0),
                        },
                    },
                    effect: sample_id("effect-1"),
                    client: MachineId(sample_id("client")),
                    person: sample_id("bob"),
                    provider: "acme".into(),
                    account: "prod".into(),
                    parents: vec![sample_id("tree-1")],
                    mode: Mode::Measured,
                    quantum_ms: 1_000,
                    units: 2,
                    restrictions: vec![Restriction {
                        scope: Scope::Account,
                        row: RowKey::by_id(Name::new("policy.cap"), sample_id("r-1")),
                        version: sample_id("rv-1"),
                        cap: 80,
                    }],
                },
                purpose: "run job".into(),
                job: "job-7".into(),
                offer: "h100-spot".into(),
                price_revision: sample_id("price-v1"),
                price_row: Some(RowKey::by_id(Name::new("price.list"), sample_id("pl-1"))),
                expiry: Moment(5_000),
                absolute_end: Moment(10_000),
                tariff_duration_ms: Some(20_000),
                unit_divisor: 1,
            },
        }
    }

    #[test]
    fn quote_ask_effect_changes_when_any_bound_field_changes() {
        let base = sample_hold();
        let base_effect = quote_ask_effect(&base).unwrap();

        let mutate = |label: &str, f: fn(&mut QuoteHold)| {
            let mut copy = base.clone();
            f(&mut copy);
            assert_ne!(
                quote_ask_effect(&copy).unwrap(),
                base_effect,
                "mutating {label} must change the bound check-in effect digest"
            );
        };

        mutate("act", |q| q.act = CallId::of(&[b"act-2"]));
        mutate("verb", |q| q.verb = Name::new("bill.other"));
        mutate("requester", |q| {
            q.requester = Holder::person(sample_id("eve"))
        });
        mutate("grants", |q| q.grants = vec![sample_id("grant-2")]);
        mutate("payer", |q| q.payer = sample_id("other-payer"));
        mutate("place", |q| {
            q.place = Place::whole_world(sample_id("other-home"))
        });
        mutate("call_place", |q| {
            q.call_place = Place::whole_world(sample_id("other-call-home"))
        });
        mutate("inputs", |q| q.inputs = inputs_digest(b"input-b"));
        mutate("purpose", |q| q.quoted.purpose = "other purpose".into());
        mutate("job", |q| q.quoted.job = "job-8".into());
        mutate("offer", |q| q.quoted.offer = "a100-spot".into());
        mutate("price_revision", |q| {
            q.quoted.price_revision = sample_id("price-v2")
        });
        mutate("price_row", |q| q.quoted.price_row = None);
        mutate("expiry", |q| q.quoted.expiry = Moment(6_000));
        mutate("absolute_end", |q| q.quoted.absolute_end = Moment(12_000));
        mutate("provider", |q| q.quoted.quote.provider = "beta".into());
        mutate("account", |q| q.quoted.quote.account = "staging".into());
        mutate("ceiling", |q| q.quoted.quote.request.hold.amount = 41);
        mutate("unit", |q| {
            q.quoted.quote.request.hold.unit = Unit::new(UnitClass::Credit, Name::new("usd.cent"))
        });
        mutate("quote_effect", |q| {
            q.quoted.quote.effect = sample_id("effect-2")
        });
        mutate("restrictions", |q| q.quoted.quote.restrictions[0].cap = 79);
    }

    proptest! {
        #[test]
        fn prop_checked_ceiling_exact_round_up(
            duration_ms in 0u64..1_000_000_000,
            quantum_ms in 0u64..1_000_000,
            units in 0u64..1_000_000,
            divisor in 0u64..100_000,
        ) {
            let res = checked_ceiling(duration_ms, quantum_ms, units, divisor);
            if duration_ms == 0 || quantum_ms == 0 || units == 0 || divisor == 0 {
                prop_assert_eq!(res, Err(CeilingError::ZeroInput));
            } else {
                let quanta = u128::from(duration_ms.div_ceil(quantum_ms));
                let sub = quanta * u128::from(units);
                let expected = sub.div_ceil(u128::from(divisor));
                if let Ok(c) = u64::try_from(expected) {
                    prop_assert_eq!(res, Ok(c));
                    prop_assert!(u128::from(c) * u128::from(divisor) >= sub);
                    prop_assert!(u128::from(c - 1) * u128::from(divisor) < sub);
                } else {
                    prop_assert_eq!(res, Err(CeilingError::Overflow));
                }
            }
        }

        #[test]
        fn prop_fits_room_matches_checked_room(
            upper_bound in any::<u64>(),
            cap in any::<u64>(),
            settled in any::<u64>(),
            live in any::<u64>(),
        ) {
            let fit = fits_room(upper_bound, cap, settled, live);
            let room = checked_room(cap, settled, live);
            let sum = u128::from(settled) + u128::from(live) + u128::from(upper_bound);
            if sum > u128::from(u64::MAX) {
                prop_assert_eq!(fit, Err(CeilingError::Overflow));
            } else {
                let admitted = fit.unwrap();
                prop_assert_eq!(admitted, sum <= u128::from(cap));
                let r = room.unwrap();
                if u128::from(settled) + u128::from(live) <= u128::from(cap) {
                    prop_assert_eq!(admitted, upper_bound <= r);
                } else {
                    prop_assert!(!admitted);
                }
            }
        }
    }
}
