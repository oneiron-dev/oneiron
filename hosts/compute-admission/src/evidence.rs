//! What is true of a line and of a lease, read from the core and never from a row of a pack.

use crate::{gpu_compat::shared_lines, need, refuse};
use core_base::{fingerprint::Id, register::Name, register::Refusal};
use core_gate::{Gate, meter::Reading, meter::Stage, types::Times};
use core_line::{Cap, HoldId, HoldStage, LineId, LineRow, Unit, UnitClass};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use core_setting::{KeyTable, Value};
use forms_compute::names::{key, words};
use forms_compute::{BillUnitClass, LineRef, MeterLink, PayerBinding, Revision, kit::idem, rent::ComputeOffer};
use pack_budget_presets::policy::{Kind, Scope, Use};
use pack_budget_presets::{kinds::TABLE_LIMITS, limits_snapshot, policy};
use pack_compute_scheduler::forms::stored::{self, Kept, OfAccount};
use pack_compute_scheduler::forms::{AccountRow, BoxUsageRow, CreditBucketRow, DomainRow, FundingPolicyRow, PermitRow};
use pack_compute_scheduler::{ledger::account_name, permit};
use std::collections::BTreeMap;

/// Which lines are asked about: those of one place, or some of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedQuery {
    pub place: Place,
    /// Empty: every line of the place.
    pub lines: Vec<LineRef>,
}

/// One line as the core holds it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineStands {
    pub line: LineId,
    pub unit: Unit,
    pub payer: Id,
    pub issuer: Id,
    pub generation: u64,
    /// `None`: no cap is in force, and nothing is admitted on it.
    pub cap: Option<u64>,
    pub held: u64,
    pub spent: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoritativeView {
    pub at: Moment,
    pub lines: Vec<LineStands>,
    /// The holds that stand open for a lease.
    pub open: Vec<MeterLink>,
}

/// A provider's final word on one lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvidence {
    /// It posted the charge.
    Posted { evidence: Id, amount: u64 },
    /// It posts none: the time by its own clock, at the pinned tariff.
    Clocked { evidence: Id, billed_ms: u64 },
    /// The create surely never left, or made nothing.
    NeverMade { evidence: Id },
}

/// The lines of the place and what is held on them for its leases. A line that is not of the place is left out.
pub fn inspect(gate: &Gate, query: ScopedQuery, times: Times) -> Result<AuthoritativeView, Refusal> {
    let (view, at) = (gate.store_snapshot(), times.authority);
    let asked = |line: &Id| query.lines.is_empty() || query.lines.contains(line);
    let (mut lines, mut open) = (Vec::new(), Vec::new());
    for (_, row) in view.scan(&core_line::TABLE_LINE, b"") {
        let line = row.read::<LineRow>().ok_or_else(unreadable)?;
        if line.place == query.place && asked(&line.line.0) {
            lines.push(stands(&view, &line)?);
        }
    }
    for effect in rents(&view, &query.place)?.into_keys() {
        let held = gate.read_metered(effect, times)?.filter(is_open).map(|read| read.admission.lease);
        if let Some(of) = held.filter(|of| asked(&of.line.0)) {
            let (line, hold) = (of.line.0, of.hold.0);
            open.push(MeterLink { line, generation: of.generation, hold, take: of.take, effect });
        }
    }
    whole(&view)?;
    Ok(AuthoritativeView { at, lines, open })
}

fn stands(view: &dyn View, row: &LineRow) -> Result<LineStands, Refusal> {
    let keys = KeyTable::build([(Name::new("line"), core_line::cap_key())])?;
    let cap = core_line::cap_in_force(view, &keys, row)?;
    let cap = if let Cap::AtMost(cap) = cap { Some(cap) } else { None };
    let count = core_line::read_line_count(view, &row.line)?;
    let (line, unit, payer, issuer) = (row.line, row.unit.clone(), row.payer, row.issuer.0);
    Ok(LineStands { line, unit, payer, issuer, generation: row.generation, cap, held: count.held, spent: count.spent })
}

pub(crate) fn is_open(read: &Reading) -> bool {
    !matches!(read.stage, Stage::Settled | Stage::Returned)
}

fn unreadable() -> Refusal {
    refuse(words::IN_DOUBT, "a row that counts does not read")
}

/// A part of the store that could not be read never counts as no row.
fn whole(view: &dyn View) -> Result<(), Refusal> {
    view.fault().map_or(Ok(()), Err)
}

/// The scheduler's row at this key.
pub(crate) fn kept<T: Kept>(view: &dyn View, at: &RowKey) -> Result<(Row, T), Refusal> {
    let row = view.get(at);
    whole(view)?;
    let row = row.ok_or_else(|| refuse(words::NOT_FOUND, format!("no {} is here", T::KIND)))?;
    let form = T::of(&row).ok_or_else(unreadable)?;
    Ok((row, form))
}

/// Every row of one kind. One that does not read refuses them all.
pub(crate) fn every<T: Kept>(view: &dyn View) -> Result<Vec<T>, Refusal> {
    let rows = view.scan(&T::KIND, b"");
    whole(view)?;
    rows.iter().map(|(_, row)| T::of(row)).collect::<Option<_>>().ok_or_else(unreadable)
}

/// What the scheduler keeps of one effect: its attempt while that is its round, and its create once it was asked for.
pub(crate) type Rent = (Option<PermitRow>, Option<BoxUsageRow>);

/// Every effect of the place that money may be held for.
pub(crate) fn rents(view: &dyn View, place: &Place) -> Result<BTreeMap<Id, Rent>, Refusal> {
    let permits = every::<PermitRow>(view)?.into_iter().filter(|one| one.key.place == *place);
    let permits = permits.filter_map(|one| Some((one.effect?, (Some(one), None))));
    let mut all: BTreeMap<Id, Rent> = permits.collect();
    for one in every::<BoxUsageRow>(view)?.into_iter().filter(|one| one.key.place == *place) {
        let of_it = all.entry(one.effect).or_default();
        of_it.1 = Some(one);
    }
    Ok(all)
}

/// An attempt whose money may be held: everything it rests on was read and compared.
pub(crate) struct Proven {
    pub permit: PermitRow,
    pub permit_rev: Revision,
    pub offer: ComputeOffer,
    pub effect: Id,
    pub line: LineRow,
    /// The Owner's signed limits in force that give authority for it.
    pub authorities: Vec<Revision>,
}

/// Proves of the offer in the permit what its pack cannot read, and reads again what the choice was made under.
pub(crate) fn prove(gate: &Gate, (row, permit): &(Row, PermitRow), times: Times) -> Result<Proven, Refusal> {
    let (view, now) = (gate.store_snapshot(), times.authority);
    let changed = || refuse(words::OFFER_CHANGED, "it is not what was chosen");
    let (offer, effect) = permit.plan.clone().zip(permit.effect).ok_or_else(changed)?;
    let ((id, period), pay) = offer.bucket.zip(offer.pay.as_ref()).ok_or_else(changed)?;
    let its = effect == idem::effect_id(&permit.key, permit.round, &idem::offer_digest(&offer));
    its.then_some(()).ok_or_else(changed)?;
    need(now < offer.expires && now < offer.latest_accept, words::OFFER_EXPIRED, "the offer is over")?;
    let on = gate.machine_setting_in_force(&key::ENABLED) == Some(Value::Bool(true));
    need(on, words::OFF, "the scheduler is off")?;
    let (at, bucket) = kept::<CreditBucketRow>(&view, &stored::bucket(&id, &period))?;
    let (account_at, account) = kept::<AccountRow>(&view, &stored::account(&offer.provider, &offer.account))?;
    let (policy_at, policy) = kept::<FundingPolicyRow>(&view, &bucket.policy.row)?;
    let mut rows = [account.rev(&account_at), bucket.rev(&at), policy.rev(&policy_at)];
    rows.sort_by(|a, b| a.row.cmp(&b.row));
    let same = rows[..] == permit.approved[..]
        && bucket.pay.as_ref() == Some(pay)
        && (bucket.at(), &offer.unit, &offer.funding) == (offer.at(), &pay.unit, &bucket.tier);
    need(same, words::OFFER_CHANGED, "it was enrolled anew since")?;
    need(account.enabled_for_create && policy.enabled, words::ACCOUNT_OFF, "its account or its policy is off")?;
    need((1..=policy.per_act_max).contains(&offer.maximum), words::CAP_REACHED, "its policy allows less an act")?;
    for id in permit::domains_of(&account) {
        let (_, domain) = kept::<DomainRow>(&view, &stored::domain(&id))?;
        permit::may_lock(&domain, &permit.key).map_err(|no| refuse(no.word, "what it draws on is shut or taken"))?;
    }

    let line = core_line::read_line(&view, &LineId(pay.line));
    let line = line.ok_or_else(|| refuse(words::NO_LINE, "the line is not here"))?;
    // The class is compared for itself: a name proves none.
    let exact = (classes(&line).0, &line.unit.name) == (pay.unit.class, &pay.unit.name)
        && (line.payer, line.place) == (pay.payer, bucket.place)
        && (line.issuer.0, line.generation) == (pay.issuer, pay.generation)
        && pay.issuer == gate.machine();
    need(exact, words::LINE_MISMATCH, "the line is another than was enrolled")?;
    let has = stands(&view, &line)?;
    // What is held for this very act already, from before a stop, is its own.
    let own = gate.read_metered(effect, times)?.filter(is_open).map(|read| read.hold);
    let others = has.held.saturating_sub(own.as_ref().map_or(0, |hold| hold.amount));
    let taken = others.checked_add(has.spent);
    let left = has.cap.zip(taken).and_then(|(cap, taken)| cap.checked_sub(taken));
    let room = left.is_some_and(|left| left >= offer.maximum);
    need(room, words::CAP_REACHED, "the line has no cap, or no room under it")?;
    let apart = shared_lines(&[pay.line], &older_lines(gate, pay.line)).is_empty();
    need(apart, words::UNMANAGED_OVERLAP, "the older rents draw on it too")?;
    let (permit, permit_rev, authorities) = (permit.clone(), permit.rev(row), Vec::new());
    let mut of = Proven { permit, permit_rev, offer, effect, line, authorities };
    of.authorities = signed(&view, &of, own.map(|hold| hold.hold), now)?;
    whole(&view).map(|()| of)
}

fn classes(line: &LineRow) -> (BillUnitClass, policy::Class) {
    match line.unit.class {
        UnitClass::Cash => (BillUnitClass::Cash, policy::Class::Cash),
        UnitClass::Credit => (BillUnitClass::Credit, policy::Class::Credit),
        UnitClass::ComputeSeconds => (BillUnitClass::ComputeSeconds, policy::Class::ComputeSeconds),
    }
}

/// Of the lines the older rents of the pack `gpu` may draw on, this one if it is among them. Where their setting does
/// not read, it names none for them either: then they draw on nothing.
fn older_lines(gate: &Gate, line: Id) -> Vec<Id> {
    let older = gate.machine_setting_in_force(&Name::new("gpu.rent.accounts"));
    let Some(Value::Map(accounts)) = older else { return Vec::new() };
    let (hex, named) = (line.to_hex(), accounts.into_values());
    let named = named.flat_map(|of| if let Value::List(lines) = of { lines } else { vec![of] });
    let its = |one: &Value| matches!(one, Value::Text(text) if text.eq_ignore_ascii_case(&hex));
    named.filter(its).map(|_| line).collect()
}

/// The Owner's signed limits over this rent: none pauses it, one in force gives authority where any was ever written for
/// such a line, and what they leave covers the whole of it. Those that give authority are answered.
fn signed(view: &dyn View, of: &Proven, own: Option<HoldId>, at: Moment) -> Result<Vec<Revision>, Refusal> {
    let Proven { permit, offer, line: row, .. } = of;
    let (provider, class, unit) = (offer.provider.to_string(), classes(row).1, row.unit.name.clone());
    let scope = Scope {
        line: policy::LineKey { provider, payer: row.payer, class, unit },
        place: permit.key.place,
        account: Some(account_name(&offer.account)),
        person: Some(permit.beneficiary),
        tree: None,
        project: None,
        purpose: Some(permit.work.purpose.clone()).filter(|text| !text.trim().is_empty()),
    };
    let usage = usage(view, offer, &scope, own)?;
    let ask = policy::QueryContext { scope: &scope, ancestors: &[], at, line_cap: None, usage: &usage };
    let signed = limits_snapshot(view)?;
    let shown = policy::show_amount(&signed, &ask, offer.maximum).map_err(|_| unreadable())?;
    let of = |kind| {
        let has = move |one: &&policy::Entry| one.change.limits.iter().any(|of| of.kind == kind);
        shown.effective.iter().filter(has).map(|one| one.signed.act).collect::<Vec<Id>>()
    };
    need(of(Kind::Pause).is_empty(), words::STOP_NEW, "a signed limit pauses it")?;
    let mut limits = signed.history.iter().flat_map(|one| &one.change.limits);
    let must = row.unit.class == UnitClass::Cash || limits.any(|one| one.scope.line == shown.scope.line);
    let live = of(Kind::Authority);
    let given = shown.allowed && !(must && live.is_empty());
    need(given, words::CAP_REACHED, "the signed limits do not cover it")?;
    let gives = |row: &Row| row.read_in_form::<policy::Entry>().is_ok_and(|one| live.contains(&one.signed.act));
    let rows = view.scan(&TABLE_LIMITS, b"").into_iter().filter(|(_, row)| gives(row));
    Ok(rows.map(|(at, row)| Revision { row: RowKey::new(TABLE_LIMITS, at), version: row.version() }).collect())
}

/// Every hold on a line that is enrolled for this provider and payer in this unit, at the account it is enrolled for.
/// Whoever drew it, it counts; `own` does not.
fn usage(view: &dyn View, offer: &ComputeOffer, asked: &Scope, own: Option<HoldId>) -> Result<Vec<Use>, Refusal> {
    let same = |pay: &PayerBinding| (pay.payer, &pay.unit) == (asked.line.payer, &offer.unit);
    let of_it = every::<CreditBucketRow>(view)?.into_iter().filter(|one| one.provider == offer.provider);
    let drawn = of_it.filter_map(|one| Some((one.pay.filter(same)?.line, one.account)));
    let drawn: BTreeMap<Id, Id> = drawn.collect();
    let mut all = Vec::new();
    for (_, row) in view.scan(&core_line::TABLE_HOLD, b"") {
        let hold = core_line::hold_row_of(&row).ok_or_else(unreadable)?;
        let (held, spent) = match hold.stage {
            HoldStage::GivenBack | HoldStage::WrittenOff => continue,
            HoldStage::Spent => (0, hold.charged),
            _ => (hold.amount, 0),
        };
        if let Some(account) = drawn.get(&hold.line.0).filter(|_| Some(hold.hold) != own) {
            let scope = Scope { account: Some(account_name(account)), ..asked.clone() };
            let (key, at, occupied) = (hold.hold.0, row.stamp.when, held > 0);
            all.push(Use { key, scope, ancestors: Vec::new(), at, held, spent, occupied });
        }
    }
    Ok(all)
}
