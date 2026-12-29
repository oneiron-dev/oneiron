//! A key has one booking. Only a new, confirmed loss can consume another start;
//! only a funded custody step can move its disk deadline.
use super::forms::{Ask, Offer, checked, decode, encode, quoted};
use super::wire::{self, Class, Confirmation, Disk, Pod, Snapshot};
use super::{
    BOOK, D, L, MAX_NEW, MAX_OPEN, PACK, POLICY, Q, STATEMENT, Statement, TOLD, U, refuse,
};
use crate::gce::body::FAR_SIDE_ANSWERED_4XX;
use crate::rent_port::{self as rent, RentDown, RentLookUp, RentState, UpTold};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CoreCalls, OutcomeTold, OutsideOutcome, PortCall, RequestKey,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Policy {
    owner_cents: u64,
    committed: u64,
    outstanding: u64,
    permission: u64,
    grant_until: u64,
    classes: Vec<String>,
    public_package: bool,
    public_model: bool,
    reproducible: bool,
    rate_cents: u64,
    band_cents: u64,
    above_rate_cents: u64,
    #[serde(flatten)]
    plan: Plan,
}

/// What was bought, distinct from the changing issuer facts that permit each purchase.
#[derive(Serialize, Deserialize)]
struct Plan {
    package: String,
    model: String,
    stream: bool,
    bid_cents: u64,
    gpu_ms: u64,
    max_restarts: u64,
    setup_ms: u64,
    teardown_ms: u64,
    recovery_ms: u64,
    wait_ms: u64,
    step_ms: u64,
    fetch_ms: u64,
    close_bps: u64,
    close_cents: u64,
}

fn plain(value: &Value) -> Json {
    match value {
        Value::Map(fields) => {
            Json::Object(fields.iter().map(|(k, v)| (k.clone(), plain(v))).collect())
        }
        Value::List(items) => Json::Array(items.iter().map(plain).collect()),
        Value::Int(n) => Json::from(*n),
        Value::Bool(b) => Json::from(*b),
        Value::Text(s) => Json::from(s.clone()),
        _ => Json::Null,
    }
}

fn required(ok: bool, why: &str) -> Result<(), Refusal> {
    if ok { Ok(()) } else { Err(refuse(why)) }
}

fn overflow() -> Refusal {
    refuse("time or price outside the representable range")
}

fn add(a: u64, b: u64) -> Result<u64, Refusal> {
    a.checked_add(b).ok_or_else(overflow)
}

impl Policy {
    fn read(cx: &ActContext) -> Result<Self, Refusal> {
        let value = cx
            .settings
            .get(&POLICY)
            .ok_or_else(|| refuse("no policy"))?;
        let p: Policy =
            serde_json::from_value(plain(value)).map_err(|_| refuse("incomplete spot policy"))?;
        required(
            p.public_package && p.public_model && p.reproducible,
            "private or irreproducible workload",
        )?;
        required(
            !p.plan.package.is_empty() && !p.plan.model.is_empty(),
            "unnamed workload",
        )?;
        required(
            p.plan.fetch_ms <= p.plan.step_ms && p.plan.step_ms > 0,
            "invalid custody step",
        )?;
        required(
            p.outstanding <= p.committed,
            "outstanding is part of committed",
        )?;
        Ok(p)
    }

    fn accepts(&self, class: &str) -> bool {
        self.classes.is_empty() || self.classes.iter().any(|c| c == class)
    }

    fn pick<'a>(&self, ask: &Ask, live: &'a Snapshot) -> Result<&'a Class, Refusal> {
        let matches = |wanted: &str, got: &str| wanted.is_empty() || wanted == got;
        live.catalogue
            .iter()
            .filter(|c| self.accepts(&c.class))
            .filter(|c| matches(&ask.rent.class, &c.class) && matches(&ask.rent.region, &c.region))
            .filter(|c| ask.candidates.is_empty() || ask.candidates.contains(&c.class))
            .min_by_key(|c| c.cents)
            .ok_or_else(|| refuse("no eligible class and region"))
    }

    /// `local` already includes the proposed reservation. Outstanding is not added twice.
    fn fund(
        &self,
        live: &Snapshot,
        local: u64,
        until: u64,
        spot: u64,
        bid: u64,
    ) -> Result<(), Refusal> {
        let total = add(self.committed, local)?;
        let balance = live.balance.ok_or_else(|| refuse("balance unconfirmed"))?;
        required(total <= balance.min(self.owner_cents), "lifetime ceiling")?;
        required(
            local <= self.permission && until <= self.grant_until,
            "insufficient permission",
        )?;
        let band = if total > self.band_cents {
            self.above_rate_cents
        } else {
            self.rate_cents
        };
        required(
            spot <= bid && bid <= band.min(self.plan.bid_cents),
            "spot or bid exceeds maximum",
        )
    }
}

fn gib(ask: &Ask) -> u64 {
    ask.rent.request.disk_mib.div_ceil(1024)
}

fn validate(ask: &Ask, plan: &Plan) -> Result<(), Refusal> {
    required(
        ask.count == 1 && ask.currency == Name::new("usd.cent"),
        "expected one GPU and USD cents",
    )?;
    required(
        ask.span > 0 && ask.span <= plan.gpu_ms,
        "invalid GPU duration",
    )
}

impl Plan {
    fn duration(&self, span: u64) -> Result<u64, Refusal> {
        [self.setup_ms, self.teardown_ms, self.recovery_ms]
            .into_iter()
            .try_fold(span, add)
    }

    fn reserve(&self, opening: u64) -> Result<u64, Refusal> {
        let margin = (u128::from(opening) * u128::from(self.close_bps)).div_ceil(10_000);
        let margin = u64::try_from(margin).map_err(|_| overflow())?;
        add(add(opening, margin)?, self.close_cents)
    }
}

/// Sum in microdollar-milliseconds. The single conversion to cents rounds UP, even
/// for a sub-cent fraction shared by the GPU, rounded-up GiB and address.
fn cost(live: &Snapshot, gib: u64, bid: u64, gpu_ms: u64, held_ms: u64) -> Result<u64, Refusal> {
    const MICROS_PER_CENT: u128 = 10_000;
    const MS_PER_HOUR: u128 = 3_600_000;
    let extras = (u128::from(live.disk_micros) * u128::from(gib)) + u128::from(live.address_micros);
    let held = extras.checked_mul(held_ms.into()).ok_or_else(overflow)?;
    let compute = (u128::from(bid) * MICROS_PER_CENT)
        .checked_mul(gpu_ms.into())
        .ok_or_else(overflow)?;
    let total = held.checked_add(compute).ok_or_else(overflow)?;
    u64::try_from(total.div_ceil(MICROS_PER_CENT * MS_PER_HOUR)).map_err(|_| overflow())
}

fn price(
    ask: Ask,
    read_at: Moment,
    policy: &Policy,
    live: &Snapshot,
    local: u64,
) -> Result<Offer, Refusal> {
    let plan = &policy.plan;
    let row = policy.pick(&ask, live)?;
    let duration = plan.duration(ask.span)?;
    let held = add(duration, plan.wait_ms)?;
    let until = add(read_at.0, held)?;
    required(until <= ask.limit.0, "custody exceeds absolute limit")?;
    let opening = add(
        live.fixed,
        cost(live, gib(&ask), plan.bid_cents, duration, held)?,
    )?;
    let maximum = plan.reserve(opening)?;
    policy.fund(live, add(local, maximum)?, until, row.cents, plan.bid_cents)?;
    let terms = encode(&(
        (&ask, &row.class, &row.region, read_at, live.expires),
        (plan, row.cents, duration, held, gib(&ask)),
        (
            live.disk_micros,
            live.address_micros,
            live.fixed,
            opening,
            maximum,
        ),
        (live.end, live.max, live.disk_end),
    ));
    let tariff = Id::of(Purpose::new("rented.nebius.tariff"), &[&terms]);
    Ok(Offer {
        ask,
        pack: PACK,
        class: row.class.clone(),
        region: row.region.clone(),
        read_at,
        expires: Moment(live.expires),
        ends_at: Moment(add(read_at.0, duration)?),
        tariff,
        opening,
        maximum,
        supported: live.supported(),
        custody_until: Moment(until),
        terms,
    })
}

#[derive(Serialize, Deserialize)]
struct Renewal {
    request: RequestKey,
    until: u64,
}

#[derive(Serialize, Deserialize)]
struct Booking {
    key: Id,
    offer: Offer,
    plan: Plan,
    booked: u64,
    custody_until: u64,
    unresolved: bool,
    last_start: Moment,
    starts_at_instant: u64,
    lost: bool,
    restarts: u64,
    // Taking a start consumes the last loss immediately, before the send can leave.
    creating: Option<RequestKey>,
    current: Option<String>,
    disk: Option<String>,
    gpu: BTreeMap<String, u64>,
    bills: BTreeMap<String, u64>,
    renewal: Option<Renewal>,
    deleting: BTreeMap<String, RequestKey>,
    closing: bool,
    verified: bool,
    closed: bool,
}

fn total(values: &BTreeMap<String, u64>) -> Result<u64, Refusal> {
    values.values().copied().try_fold(0, add)
}

fn observe(values: &mut BTreeMap<String, u64>, id: &str, n: u64) {
    let entry = values.entry(id.to_owned()).or_default();
    *entry = (*entry).max(n);
}

impl Booking {
    fn new(key: Id, offer: Offer, plan: Plan) -> Self {
        Self {
            key,
            plan,
            booked: offer.maximum,
            custody_until: offer.custody_until.0,
            offer,
            last_start: Moment::default(),
            starts_at_instant: 0,
            lost: false,
            restarts: 0,
            creating: None,
            current: None,
            disk: None,
            gpu: BTreeMap::new(),
            bills: BTreeMap::new(),
            renewal: None,
            deleting: BTreeMap::new(),
            unresolved: false,
            closing: false,
            verified: false,
            closed: false,
        }
    }

    fn account(&self) -> Id {
        self.offer.ask.rent.account
    }

    fn labelled(&self, account: &str, key: &str) -> bool {
        self.key.to_hex() == key && self.account().to_hex() == account
    }

    fn owns(&self, pod: &Pod) -> bool {
        self.labelled(&pod.account, &pod.key) && self.disk.as_ref() == Some(&pod.disk)
    }

    fn disk_at<'a>(&self, live: &'a Snapshot) -> Option<&'a Disk> {
        live.disks
            .iter()
            .find(|d| self.disk.as_ref() == Some(&d.id) && self.labelled(&d.account, &d.key))
    }

    fn current_at<'a>(&self, live: &'a Snapshot) -> Option<&'a Pod> {
        live.pods
            .iter()
            .find(|p| self.current.as_ref() == Some(&p.id) && self.owns(p))
    }

    // A matching GET can reveal a create after an inconclusive effect lookup. A
    // retained row from before this request is never evidence for the next start.
    fn discover(&mut self, live: &Snapshot) -> bool {
        let latest = live
            .pods
            .iter()
            .rev()
            .find(|p| self.labelled(&p.account, &p.key));
        latest.is_some_and(|p| self.accept(&p.id, &p.disk))
    }

    fn reconcile(&mut self, live: &Snapshot) {
        if self.current.is_none() && self.creating.is_none() {
            self.discover(live);
        }
        if let Some(step) = &self.renewal
            && self.disk_at(live).is_some_and(|d| d.until == step.until)
        {
            self.confirm_step(step.until);
        }
        if self.current_at(live).is_some_and(|p| p.state == "taken") {
            self.lost = true;
        }
    }

    fn record(&mut self, live: &Snapshot) {
        self.reconcile(live);
        for pod in &live.pods {
            if self.owns(pod) && self.gpu.contains_key(&pod.id) {
                observe(&mut self.gpu, &pod.id, pod.billed_ms);
            }
        }
        for bill in &live.bills {
            if self.gpu.contains_key(&bill.id) || self.disk.as_ref() == Some(&bill.id) {
                observe(&mut self.bills, &bill.id, bill.cents);
            }
        }
    }

    fn statement(&self) -> Result<Statement, Refusal> {
        Ok(Statement {
            opening: self.offer.opening,
            booked: self.booked,
            measured: (!self.bills.is_empty())
                .then(|| total(&self.bills))
                .transpose()?,
            priced: self.plan.bid_cents,
            gpu_ms: total(&self.gpu)?,
            unresolved: self.unresolved,
            custody_until: self.custody_until,
        })
    }

    fn gone(&self) -> Result<RentState, Refusal> {
        Ok(RentState::Gone {
            billed_ms: Some(total(&self.gpu)?),
        })
    }

    fn state(&self, live: &Snapshot) -> RentState {
        match self.current_at(live) {
            Some(p) if p.state == "running" => RentState::Up {
                resource: p.id.clone(),
                rate: p.rate,
                machine: None,
            },
            Some(p) if p.state == "taken" => RentState::TakenAway,
            _ => RentState::CannotTell,
        }
    }

    fn save(&self, cx: &ActContext, previous: Option<&Row>) -> Result<Batch, Refusal> {
        let key = RowKey::by_id(BOOK, self.key);
        let place = previous.map_or(cx.place, |r| r.place);
        let expected = previous.map_or(Expected::Absent, |r| Expected::Version(r.version()));
        let draft = Draft::in_form(key.clone(), BOOK, place, self)
            .map_err(|_| refuse("invalid booking"))?;
        Ok(Batch::new().expect(key, expected).put(draft))
    }
}

fn stored(row: &Row) -> Result<Booking, Refusal> {
    row.read_in_form().map_err(|_| refuse("unreadable booking"))
}

fn find(
    view: &dyn View,
    cx: &ActContext,
    key: Id,
    account: Id,
) -> Result<Option<(Row, Booking)>, Refusal> {
    let Some(row) = view.get(&RowKey::by_id(BOOK, key)) else {
        return Ok(None);
    };
    let book = stored(&row)?;
    required(
        book.account() == account && row.place.is_inside(&cx.place),
        "wrong account or place",
    )?;
    Ok(Some((row, book)))
}

#[derive(Default)]
struct Usage {
    exposure: u64,
    open: u64,
    starts: u64,
}

/// Limits belong to the door, not the customer or account. A terminal booking still
/// counts towards lifetime spend. An invoice above its reservation increases exposure.
fn usage(cx: &ActContext, view: &dyn View, live: &Snapshot) -> Result<Usage, Refusal> {
    let mut used = Usage::default();
    for (_, row) in view.scan(&BOOK, b"") {
        let mut book = stored(&row)?;
        book.record(live);
        used.exposure = add(used.exposure, book.booked.max(total(&book.bills)?))?;
        used.open += u64::from(!book.closed);
        if book.last_start == cx.at {
            used.starts = add(used.starts, book.starts_at_instant)?;
        }
    }
    Ok(used)
}

fn cap(cx: &ActContext, key: Name) -> Result<u64, Refusal> {
    cx.settings
        .get(&key)
        .and_then(Value::as_int)
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| refuse("missing door limit"))
}

fn answer<T: Serialize>(result: &T, batch: Batch) -> Answer {
    Answer {
        output: encode(result),
        batch,
        ..Answer::default()
    }
}

fn quote(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    ask: Ask,
) -> Result<Answer, Refusal> {
    let policy = Policy::read(cx)?;
    validate(&ask, &policy.plan)?;
    let live = wire::snapshot(core)?;
    required(cx.at.0 < live.expires, "stale spot price")?;
    let offer = price(ask, cx.at, &policy, &live, usage(cx, view, &live)?.exposure)?;
    Ok(Answer {
        output: quoted(&offer),
        ..Answer::default()
    })
}

impl Booking {
    fn start(
        &mut self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        remaining: u64,
    ) -> Result<(), Refusal> {
        let order = json!({
            "kind": "create", "account": self.account().to_hex(), "key": self.key.to_hex(),
            "class": self.offer.class, "region": self.offer.region,
            "stopAt": self.offer.ends_at.0, "custodyUntil": self.custody_until,
            "gpuCount": self.offer.ask.count, "gpuMs": remaining,
            "maxCents": self.plan.bid_cents, "scratchGiB": gib(&self.offer.ask),
            "disk": self.disk, "package": self.plan.package, "stream": self.plan.stream,
        });
        self.creating = Some(wire::post(core, order)?);
        self.current = None;
        self.lost = false;
        self.starts_at_instant = if self.last_start == cx.at {
            add(self.starts_at_instant, 1)?
        } else {
            1
        };
        self.last_start = cx.at;
        Ok(())
    }

    /// Existing bookings never change package or raise their bid. The old tariff's
    /// expiry is not a lease: a further paid step requires a fresh snapshot.
    fn authorize(
        &self,
        policy: &Policy,
        live: &Snapshot,
        now: u64,
        local: u64,
        until: u64,
    ) -> Result<(), Refusal> {
        required(
            live.supported() && now < live.expires,
            "no current enforceable price",
        )?;
        required(until <= self.offer.ask.limit.0, "past the order deadline")?;
        let plan = &policy.plan;
        let same = plan.package == self.plan.package
            && plan.model == self.plan.model
            && plan.stream == self.plan.stream;
        required(
            same && policy.accepts(&self.offer.class),
            "workload no longer authorized",
        )?;
        let class = live
            .catalogue
            .iter()
            .find(|c| c.class == self.offer.class && c.region == self.offer.region)
            .ok_or_else(|| refuse("no live spot"))?;
        policy.fund(live, local, until, class.cents, self.plan.bid_cents)
    }

    fn remaining(&self, policy: &Policy, now: Moment, live: &Snapshot) -> Result<u64, Refusal> {
        required(!self.closing && now < self.offer.ends_at, "lease ended")?;
        required(
            self.restarts < self.plan.max_restarts.min(policy.plan.max_restarts),
            "restart limit",
        )?;
        let allowance = self.offer.ask.span.min(policy.plan.gpu_ms);
        let left = allowance.saturating_sub(total(&self.gpu)?);
        required(left > 0, "GPU allowance spent")?;
        let disk = self
            .disk_at(live)
            .ok_or_else(|| refuse("original disk missing"))?;
        required(
            disk.until == self.custody_until && !disk.verified && !disk.failed,
            "disk in custody",
        )?;
        required(
            !live.pods.iter().any(|p| self.owns(p) && p.state != "taken"),
            "loss not established",
        )?;
        Ok(left)
    }
}

struct Entry<'a> {
    cx: &'a ActContext,
    core: &'a dyn CoreCalls,
    policy: Policy,
    live: Snapshot,
    used: Usage,
}

impl Entry<'_> {
    fn first(self, key: Id, offer: Offer) -> Result<Answer, Refusal> {
        required(
            self.used.open < cap(self.cx, MAX_OPEN)?,
            "open booking limit",
        )?;
        required(
            offer.read_at <= self.cx.at && self.cx.at < offer.expires,
            "offer not current",
        )?;
        let expected = price(
            offer.ask.clone(),
            offer.read_at,
            &self.policy,
            &self.live,
            self.used.exposure,
        )?;
        required(
            offer == expected && offer.supported,
            "terms changed or not enforceable",
        )?;
        let mut book = Booking::new(key, offer, self.policy.plan);
        let known = self.live.pods.iter().any(|p| p.key == key.to_hex())
            || self.live.disks.iter().any(|d| d.key == key.to_hex());
        required(!known, "provider already knows this key")?;
        book.start(self.cx, self.core, book.offer.ask.span)?;
        Ok(answer(&RentState::Asked, book.save(self.cx, None)?))
    }

    fn resume(self, row: Row, mut book: Booking, offer: Offer) -> Result<Answer, Refusal> {
        required(book.offer == offer, "not the original offer")?;
        book.record(&self.live);
        let mut state = book.state(&self.live);
        if state == RentState::TakenAway {
            let left = book.remaining(&self.policy, self.cx.at, &self.live)?;
            book.authorize(
                &self.policy,
                &self.live,
                self.cx.at.0,
                self.used.exposure,
                book.custody_until,
            )?;
            book.start(self.cx, self.core, left)?;
            book.restarts += 1;
            state = RentState::Asked;
        }
        Ok(answer(&state, book.save(self.cx, Some(&row))?))
    }
}

fn up(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    (key, offer): (Id, Offer),
) -> Result<Answer, Refusal> {
    let previous = find(view, cx, key, offer.ask.rent.account)?;
    if let Some((_, book)) = &previous
        && book.closed
    {
        return Ok(answer(&book.gone()?, Batch::new()));
    }
    let policy = Policy::read(cx)?;
    validate(&offer.ask, &policy.plan)?;
    let live = wire::snapshot(core)?;
    let used = usage(cx, view, &live)?;
    required(used.starts < cap(cx, MAX_NEW)?, "start limit this turn")?;
    let entry = Entry {
        cx,
        core,
        policy,
        used,
        live,
    };
    match previous {
        Some((row, book)) => entry.resume(row, book, offer),
        None => entry.first(key, offer),
    }
}

fn read(
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    ask: RentLookUp,
) -> Result<Answer, Refusal> {
    let Some((_, mut book)) = find(view, cx, ask.key, ask.account)? else {
        required(name == &L, "no booking")?;
        return Ok(answer(&RentState::CannotTell, Batch::new()));
    };
    let state = if book.closed && book.lost {
        RentState::TakenAway
    } else if book.closed {
        book.gone()?
    } else {
        let live = wire::snapshot(core)?;
        book.record(&live);
        book.state(&live)
    };
    if name == &STATEMENT {
        return Ok(answer(&book.statement()?, Batch::new()));
    }
    Ok(answer(&state, Batch::new()))
}

impl Booking {
    fn step(
        &self,
        cx: &ActContext,
        view: &dyn View,
        live: &Snapshot,
    ) -> Result<(u64, u64), Refusal> {
        let policy = Policy::read(cx)?;
        let plan = &policy.plan;
        let until = add(self.custody_until, plan.step_ms)?;
        required(
            plan.fetch_ms == self.plan.fetch_ms && plan.step_ms == self.plan.step_ms,
            "custody terms changed",
        )?;
        let opening = cost(
            live,
            gib(&self.offer.ask),
            self.plan.bid_cents,
            plan.fetch_ms,
            plan.step_ms,
        )?;
        let extra = plan.reserve(opening)?;
        let local = add(usage(cx, view, live)?.exposure, extra)?;
        self.authorize(&policy, live, cx.at.0, local, until)?;
        Ok((until, add(self.booked, extra)?))
    }

    fn retain(
        &mut self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        live: &Snapshot,
        disk: &Disk,
        stopping: bool,
    ) -> Result<(), Refusal> {
        if self.renewal.is_some() || cx.at.0 < self.custody_until.saturating_sub(self.plan.fetch_ms)
        {
            return Ok(());
        }
        self.unresolved = true;
        // One reservation pays for one request (LN-4). Beside a stop asked for in this act the
        // paid step waits for the next Down, and the custody reads as unresolved until then.
        if stopping || disk.until != self.custody_until || cx.at.0 >= self.custody_until {
            return Ok(());
        }
        // Loss of authority never rolls back a compute stop. No effect leaves until
        // its own reservation and request have committed together.
        let Ok((until, booked)) = self.step(cx, view, live) else {
            return Ok(());
        };
        let order = json!({
            "kind":"extend", "account":self.account().to_hex(), "key":self.key.to_hex(),
            "disk":disk.id, "stopAt":until, "maxCents":self.plan.bid_cents,
            "fetchMs":self.plan.fetch_ms,
        });
        self.booked = booked;
        self.renewal = Some(Renewal {
            request: wire::post(core, order)?,
            until,
        });
        Ok(())
    }

    /// True when this act asks for the delete: one asked for before is not asked for again.
    fn remove(&mut self, core: &dyn CoreCalls, id: &str) -> Result<bool, Refusal> {
        self.closing = true;
        let asks = !self.deleting.contains_key(id);
        if asks {
            self.deleting.insert(id.to_owned(), wire::delete(core, id)?);
        }
        Ok(asks)
    }

    fn cleanup(
        &mut self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        live: &Snapshot,
    ) -> Result<RentState, Refusal> {
        self.record(live);
        let (mut active, mut stopping) = (false, false);
        for pod in &live.pods {
            if self.owns(pod) && pod.state == "running" {
                active = true;
                stopping |= self.remove(core, &pod.id)?;
            }
        }
        match self.disk_at(live) {
            Some(disk) if disk.verified => {
                self.verified = true;
                self.unresolved = false;
                self.remove(core, &disk.id)?;
            }
            Some(disk) if disk.failed => {
                self.closing = true;
                self.retain(cx, view, core, live, disk, stopping)?;
            }
            None if self.verified && !active => {
                self.closed = true;
                return self.gone();
            }
            _ => {}
        }
        Ok(RentState::Asked)
    }
}

fn down(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    ask: RentDown,
) -> Result<Answer, Refusal> {
    let Some((row, mut book)) = find(view, cx, ask.key, ask.account)? else {
        return Ok(answer(&RentState::CannotTell, Batch::new()));
    };
    if book.closed {
        return Ok(answer(&book.gone()?, Batch::new()));
    }
    let state = book.cleanup(cx, view, core, &wire::snapshot(core)?)?;
    Ok(answer(&state, book.save(cx, Some(&row))?))
}

impl Booking {
    fn accept(&mut self, id: &str, disk: &str) -> bool {
        if id.is_empty() || disk.is_empty() || id == disk || self.gpu.contains_key(id) {
            return false;
        }
        if self.disk.as_ref().is_some_and(|original| original != disk) {
            return false;
        }
        self.disk = Some(disk.to_owned());
        self.current = Some(id.to_owned());
        self.gpu.insert(id.to_owned(), 0);
        true
    }

    fn confirm_create(&mut self, outcome: &OutsideOutcome) -> bool {
        self.creating = None;
        match wire::confirmation(outcome) {
            Some(Confirmation::Created { id, disk }) => self.accept(&id, &disk),
            Some(Confirmation::Reconciled(live)) => {
                let confirmed = self.discover(&live);
                self.record(&live);
                confirmed
            }
            _ => false,
        }
    }

    fn told_create(
        &mut self,
        core: &dyn CoreCalls,
        outcome: OutsideOutcome,
    ) -> Result<(), Refusal> {
        let sent = self.confirm_create(&outcome);
        let (word, not_confirmed) = match outcome {
            OutsideOutcome::Failed { word } if word == FAR_SIDE_ANSWERED_4XX => {
                (word.to_string(), true)
            }
            OutsideOutcome::Failed { word } => (word.to_string(), false),
            _ if sent => (String::new(), false),
            _ => ("create not confirmed".into(), true),
        };
        let call = PortCall::new(rent::PORT, rent::UP_TOLD).filled_by(rent::OFFERER);
        let told = UpTold {
            key: self.key,
            sent,
            word,
            not_confirmed,
        };
        core.call_port(&call, &encode(&told), None).answered()?;
        Ok(())
    }

    fn confirm_step(&mut self, until: u64) {
        self.custody_until = until;
        self.unresolved = false;
        self.renewal = None;
    }

    fn extended(&self, outcome: &OutsideOutcome, until: u64) -> bool {
        match wire::confirmation(outcome) {
            Some(Confirmation::Extended { id }) => self.disk.as_ref() == Some(&id),
            Some(Confirmation::Reconciled(live)) => {
                self.disk_at(&live).is_some_and(|d| d.until == until)
            }
            _ => false,
        }
    }

    fn settle(
        &mut self,
        request: RequestKey,
        told: OutcomeTold,
        core: &dyn CoreCalls,
    ) -> Result<(), Refusal> {
        if self.creating == Some(request) {
            return self.told_create(core, told.outcome);
        }
        if let Some(step) = &self.renewal
            && step.request == request
        {
            if self.extended(&told.outcome, step.until) {
                self.confirm_step(step.until);
            }
        } else {
            self.deleting.retain(|_, sent| *sent != request);
        }
        Ok(())
    }

    fn pending(&self, request: RequestKey) -> bool {
        self.creating == Some(request)
            || self.renewal.as_ref().is_some_and(|r| r.request == request)
            || self.deleting.values().any(|sent| *sent == request)
    }
}

fn outcome(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    told: OutcomeTold,
) -> Result<Answer, Refusal> {
    let request = RequestKey {
        act: told.act,
        number: told.request,
    };
    for (_, row) in view.scan(&BOOK, b"") {
        let mut book = stored(&row)?;
        if book.pending(request) && row.place.is_inside(&cx.place) {
            book.settle(request, told, core)?;
            return Ok(answer(&(), book.save(cx, Some(&row))?));
        }
    }
    Ok(Answer::default())
}

pub fn run(
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    match name {
        n if n == &Q => quote(cx, view, core, decode(args)?),
        n if n == &U => up(cx, view, core, decode(args)?),
        n if n == &D => down(cx, view, core, checked(args, rent::read_whole(args))?),
        n if n == &L || n == &STATEMENT => {
            read(name, cx, view, core, checked(args, rent::read_whole(args))?)
        }
        n if n == &TOLD => outcome(
            cx,
            view,
            core,
            checked(args, postcard::from_bytes(args).ok())?,
        ),
        _ => Err(refuse("no such Nebius entry")),
    }
}
