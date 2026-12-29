//! The body of the RunPod pack: the four entries of `gpu.rent`, the outcome of its sends, the guard
//! and the statement. Every bound is read from the policy on each call, and nothing that costs
//! leaves before every check that can refuse it has passed.

use super::declaration::declaration;
use super::forms::{LeaseRow, Statement};
use super::wire::{self, Create, Ledger, Limits, Listing, Pod, Snapshot, Wanted};
use super::{PACK, keys, kinds, ports, purposes, verbs, words};
use crate::gce::body::FAR_SIDE_ANSWERED_4XX;
use crate::rent_port as rent;
use crate::rent_port::{RentDown, RentLookUp, RentQuoteAsk, RentState, RentTerms, RentUp, UpTold};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer};
use core_pack_api::{HookOutcome, HookPoint, LookUpVerdict, OutcomeTold, OutsideOutcome, Pin};
use core_pack_api::{PortCall, ReadLogged, armed_about, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

pub struct RunpodBody {
    declaration: Declaration,
}

impl RunpodBody {
    pub fn new() -> RunpodBody {
        RunpodBody {
            declaration: declaration(),
        }
    }
}

impl Default for RunpodBody {
    fn default() -> Self {
        RunpodBody::new()
    }
}

/// Guard re-arm cadence: at most 30 s ahead, landing on `stop_at` without overshooting it.
const GUARD_STEP_MS: u64 = 30_000;

fn next_guard_due(now: u64, stop_at: u64) -> Moment {
    let step = now.saturating_add(GUARD_STEP_MS);
    let due = if now < stop_at {
        step.min(stop_at)
    } else {
        step
    };
    Moment(due)
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

fn read<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, rest)) if rest.is_empty() => Ok(value),
        _ => Err(unreadable(what)),
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(value),
        batch,
        ..Answer::default()
    })
}

/// The exact 15 keys `rented.runpod.policy` may hold. Any other refuses as a forbidden field.
const POLICY_KEYS: [&str; 15] = [
    "owner_cents",
    "rate_cents",
    "run_min_ms",
    "run_max_ms",
    "committed",
    "outstanding",
    "permission",
    "grant_until",
    "classes",
    "package",
    "model",
    "public_package",
    "public_model",
    "reproducible",
    "stream",
];

type Fields = BTreeMap<String, Value>;

/// The issuer's policy, `rented.runpod.policy`, read again on each call.
struct Policy {
    limits: Limits,
    rate_cents: Option<u64>,
    run_min_ms: Option<u64>,
    run_max_ms: Option<u64>,
    grant_until: Option<u64>,
    /// The allow-list of permitted classes; `None`: all catalogue classes allowed.
    classes: Option<Vec<String>>,
    package: Option<String>,
    model: Option<String>,
    public_package: bool,
    public_model: bool,
    reproducible: bool,
    stream: bool,
}

fn bad_policy(key: &str, wanted: &str) -> Refusal {
    Refusal::new(
        words::BAD_POLICY,
        format!("the policy's {key} is not {wanted}"),
    )
}

fn forbidden(fields: &Fields, known: &[&str], of: &str) -> Result<(), Refusal> {
    match fields.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => {
            let why = format!("{of} holds the field {key}, which this filler never sends");
            Err(Refusal::new(words::FORBIDDEN_FIELD, why))
        }
        None => Ok(()),
    }
}

/// A count or an amount: absent, or an `Int` of 0 or more.
fn count(fields: &Fields, key: &str) -> Result<Option<u64>, Refusal> {
    match fields.get(key) {
        None | Some(Value::Absent) => Ok(None),
        Some(Value::Int(n)) => u64::try_from(*n)
            .map(Some)
            .map_err(|_| bad_policy(key, "0 or more")),
        Some(_) => Err(bad_policy(key, "a whole number")),
    }
}

fn flag(fields: &Fields, key: &str) -> Result<bool, Refusal> {
    match fields.get(key) {
        None | Some(Value::Absent) => Ok(false),
        Some(Value::Bool(on)) => Ok(*on),
        Some(_) => Err(bad_policy(key, "true or false")),
    }
}

fn text(fields: &Fields, key: &str) -> Result<Option<String>, Refusal> {
    match fields.get(key) {
        None | Some(Value::Absent) => Ok(None),
        Some(Value::Text(text)) => Ok(Some(text.clone())),
        Some(_) => Err(bad_policy(key, "a text")),
    }
}

/// `classes`: absent or empty list allows all catalogue classes; non-empty `Value::List` of
/// `Value::Text` is an allow-list of class names. Any other type refuses.
fn classes(fields: &Fields) -> Result<Option<Vec<String>>, Refusal> {
    match fields.get("classes") {
        None | Some(Value::Absent) => Ok(None),
        Some(Value::List(items)) if items.is_empty() => Ok(None),
        Some(Value::List(items)) => items
            .iter()
            .map(|v| v.as_text().map(str::to_string))
            .collect::<Option<Vec<String>>>()
            .map(Some)
            .ok_or_else(|| bad_policy("classes", "a list of texts")),
        Some(_) => Err(bad_policy("classes", "a list of texts")),
    }
}

impl Policy {
    fn read(fields: &Fields) -> Result<Policy, Refusal> {
        forbidden(fields, &POLICY_KEYS, "the policy")?;
        let owner_cents = count(fields, "owner_cents")?.ok_or_else(|| {
            Refusal::new(
                words::NO_CAP,
                "the policy names no owner_cents: no ceiling, no rent",
            )
        })?;
        let limits = Limits {
            owner_cents,
            committed: count(fields, "committed")?.unwrap_or(0),
            outstanding: count(fields, "outstanding")?.unwrap_or(0),
            permission: count(fields, "permission")?,
        };
        Ok(Policy {
            limits,
            rate_cents: count(fields, "rate_cents")?,
            run_min_ms: count(fields, "run_min_ms")?,
            run_max_ms: count(fields, "run_max_ms")?,
            grant_until: count(fields, "grant_until")?,
            classes: classes(fields)?,
            package: text(fields, "package")?,
            model: text(fields, "model")?,
            public_package: flag(fields, "public_package")?,
            public_model: flag(fields, "public_model")?,
            reproducible: flag(fields, "reproducible")?,
            stream: flag(fields, "stream")?,
        })
    }
}

/// The policy as it stands for this act.
fn policy(cx: &ActContext) -> Result<Policy, Refusal> {
    match cx.settings.get(&keys::POLICY) {
        Some(Value::Map(fields)) => Policy::read(fields),
        None | Some(Value::Absent) => Policy::read(&Fields::new()),
        Some(_) => Err(bad_policy("value", "a map")),
    }
}

const FORBIDDEN_WORDS: [&[u8]; 9] = [
    b"[secret:",
    b"authorization",
    b"password",
    b"bearer ",
    b"api_key",
    b"private_key",
    b"secret=",
    b"ssh-rsa",
    b"ingress=1",
];

fn contains_ascii_icase(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

fn has_rpa_token(bytes: &[u8]) -> bool {
    bytes.windows(4).enumerate().any(|(i, w)| {
        w == b"rpa_"
            && bytes[i + 4..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric())
                .count()
                >= 12
    })
}

fn has_secret_marker(bytes: &[u8]) -> bool {
    FORBIDDEN_WORDS
        .iter()
        .any(|word| contains_ascii_icase(bytes, word))
        || has_rpa_token(bytes)
}

fn no_secret(core: &dyn CoreCalls, bytes: &[u8]) -> Result<(), Refusal> {
    if let Some(pattern) = core.first_secret_pattern(bytes)? {
        let why = format!("a field reads as a secret ({pattern}): nothing is sent");
        return Err(Refusal::new(words::SECRET_FIELD, why));
    }
    if has_secret_marker(bytes) {
        let why = "a field holds a secret marker: nothing is sent";
        return Err(Refusal::new(words::SECRET_FIELD, why));
    }
    Ok(())
}

fn no_secret_value(core: &dyn CoreCalls, value: &Value) -> Result<(), Refusal> {
    match value {
        Value::Text(text) => no_secret(core, text.as_bytes()),
        Value::List(items) => items.iter().try_for_each(|v| no_secret_value(core, v)),
        Value::Map(map) => map.iter().try_for_each(|(k, v)| {
            no_secret(core, k.as_bytes())?;
            no_secret_value(core, v)
        }),
        _ => Ok(()),
    }
}

/// The policy, judged before anything is asked of RunPod: a scanned public package and a named
/// model designated public, a reproducible run that streams its required bytes home, a grant not
/// over, and no field that reads as a secret.
fn judged(cx: &ActContext, core: &dyn CoreCalls) -> Result<(Policy, String), Refusal> {
    let mut policy = policy(cx)?;
    let not_public = |what: &str| {
        let why = format!("{what}: only a scanned public package with a public model runs");
        Refusal::new(words::NOT_PUBLIC, why)
    };
    let package = policy
        .package
        .take()
        .filter(|name| !name.trim().is_empty() && policy.public_package)
        .ok_or_else(|| not_public("no package is designated public"))?;
    let model = policy
        .model
        .as_deref()
        .filter(|model| !model.trim().is_empty());
    if model.is_none() || !policy.public_model {
        return Err(not_public("no model is designated public"));
    }
    if !(policy.reproducible && policy.stream) {
        let why = "the policy asks for no reproducible run that streams its required bytes home";
        return Err(Refusal::new(words::NOT_REPRODUCIBLE, why));
    }
    if policy.grant_until.is_some_and(|until| until < cx.at.0) {
        return Err(Refusal::new(
            words::GRANT_ENDED,
            "the issuer's grant is over",
        ));
    }
    if let Some(raw) = cx.settings.get(&keys::POLICY) {
        no_secret_value(core, raw)?;
    }
    Ok((policy, package))
}

/// One `DeviceClaim` with `count == 1` is what this filler rents; any other refuses.
fn gpu_count(request: &rent::Request) -> Result<u64, Refusal> {
    match request.devices.as_slice() {
        [claim] if claim.count == 1 => Ok(u64::from(claim.count)),
        _ => Err(Refusal::new(
            words::BAD_DEVICES,
            "only one device claim with count 1 is rented",
        )),
    }
}

/// A count Setting of the pack's, as it stands for this act. Repeats no default number.
fn setting_count(cx: &ActContext, key: &Name) -> Result<u64, Refusal> {
    match cx.settings.get(key) {
        None | Some(Value::Absent) => Ok(0),
        Some(Value::Int(n)) => u64::try_from(*n).map_err(|_| bad_policy(key.as_str(), "0 or more")),
        Some(_) => Err(bad_policy(key.as_str(), "a whole number")),
    }
}

/// Counts checked before any send: `max_open == 0` or `max_new` already reached cannot improve.
fn static_admitted(cx: &ActContext, own: &Ledger) -> Result<(), Refusal> {
    let max_open = setting_count(cx, &keys::MAX_OPEN)?;
    let max_new = setting_count(cx, &keys::MAX_NEW)?;
    if max_open == 0 {
        let why = format!("{} allows 0 open leases", keys::MAX_OPEN);
        return Err(Refusal::new(words::TOO_MANY_OPEN, why));
    }
    if own.made >= max_new {
        let why = format!(
            "{} leases were made: {} allows {max_new}",
            own.made,
            keys::MAX_NEW
        );
        return Err(Refusal::new(words::TOO_MANY_NEW, why));
    }
    Ok(())
}

/// `max_open` bounds the leases still open; `max_new` every lease ever made, closed ones included.
fn admitted(cx: &ActContext, own: &Ledger) -> Result<(), Refusal> {
    let max_open = setting_count(cx, &keys::MAX_OPEN)?;
    if own.open >= max_open {
        let why = format!(
            "{} leases are open: {} allows {max_open}",
            own.open,
            keys::MAX_OPEN
        );
        return Err(Refusal::new(words::TOO_MANY_OPEN, why));
    }
    static_admitted(cx, own)
}

fn lease_key(account: &Id, key: &Id) -> RowKey {
    RowKey::by_id(
        kinds::LEASE,
        Id::of(purposes::LEASE, &[account.as_bytes(), key.as_bytes()]),
    )
}

/// The id of a journalled request: its act and its number.
pub fn request_id(act: &Id, number: u32) -> Id {
    Id::of(purposes::REQUEST, &[act.as_bytes(), &number.to_be_bytes()])
}

/// A lease by its row's key, cut to the call's place: a lease out of reach is no lease here.
fn own_lease(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<(Row, LeaseRow)> {
    let here = |row: &Row| row.kind == kinds::LEASE && row.place.is_inside(&cx.place);
    let row = view.get(key).filter(here)?;
    let lease = row.read_in_form::<LeaseRow>().ok()?;
    Some((row, lease))
}

fn lease_of(cx: &ActContext, view: &dyn View, account: &Id, key: &Id) -> Option<(Row, LeaseRow)> {
    own_lease(cx, view, &lease_key(account, key))
}

/// Every lease the act's view gives.
fn leases(view: &dyn View) -> Vec<(Row, LeaseRow)> {
    let rows = view
        .scan(&kinds::LEASE, b"")
        .into_iter()
        .map(|(_, row)| row);
    let read_lease = |row: Row| {
        let lease = row.read_in_form::<LeaseRow>().ok()?;
        Some((row, lease))
    };
    rows.filter(|row| row.kind == kinds::LEASE)
        .filter_map(read_lease)
        .collect()
}

/// What this filler's own leases hold.
fn ledger(view: &dyn View) -> Ledger {
    let add = |ledger: Ledger, (_, lease): &(Row, LeaseRow)| {
        ledger.with(lease.open, lease.booked, lease.measured)
    };
    leases(view).iter().fold(Ledger::default(), add)
}

/// Settles every stored lease of `account` against `snapshot`, returning the live ledger, the
/// batch of lease updates, and any lease keys whose bill just became measured (to disarm).
fn settled_leases(
    cx: &ActContext,
    view: &dyn View,
    account: &Id,
    snapshot: &Snapshot,
) -> Result<(Ledger, Batch, Vec<RowKey>), Refusal> {
    let mut own = Ledger::default();
    let mut batch = Batch::new();
    let mut disarmed = Vec::new();
    for (row, lease) in leases(view) {
        let after = if &lease.account == account {
            settle(lease.clone(), snapshot)
        } else {
            lease.clone()
        };
        if row.place.is_inside(&cx.place) {
            batch = batch.and(rewrite(&row, &lease, &after)?);
            if lease.measured.is_none() && after.measured.is_some() {
                disarmed.push(lease_key(&after.account, &after.key));
            }
        }
        own = own.with(after.open, after.booked, after.measured);
    }
    Ok((own, batch, disarmed))
}

/// The batch that leaves a lease as `after`: nothing when it did not change.
fn rewrite(row: &Row, before: &LeaseRow, after: &LeaseRow) -> Result<Batch, Refusal> {
    if before == after {
        return Ok(Batch::new());
    }
    let key = lease_key(&after.account, &after.key);
    let draft = Draft::in_form(key.clone(), kinds::LEASE, row.place, after);
    let draft = draft.map_err(|_| unreadable("the lease"))?;
    Ok(Batch::new()
        .expect(key, Expected::Version(row.version()))
        .put(draft))
}

/// RunPod's snapshot of the account; with `key`, of that key's pods alone. A read outside.
fn snapshot(core: &dyn CoreCalls, account: &Id, key: Option<&Id>) -> Result<Snapshot, Refusal> {
    let key = key.map(Id::to_hex);
    let request = wire::snapshot(&account.to_hex(), key.as_deref());
    let call = PortCall::new(ports::PROVIDER, ports::SNAPSHOT);
    let bytes = core.call_port(&call, &request.encode(), None).answered()?;
    let far = FarAnswer::read(&bytes).ok_or_else(|| unreadable("RunPod's answer"))?;
    Snapshot::read(&far).ok_or_else(|| unreadable("RunPod's snapshot"))
}

/// A snapshot to rent by: not past its `expires`, with RunPod's guarantee that it ends a pod at its
/// `stopAt`, and a verified balance (answered beside it).
fn fresh(snapshot: Snapshot, now: Moment) -> Result<(Snapshot, u64), Refusal> {
    if snapshot.expires.is_none_or(|expires| expires < now.0) {
        return Err(Refusal::new(
            words::STALE,
            "RunPod's snapshot is past its expires",
        ));
    }
    if snapshot.end != Some(true) {
        let why = "RunPod's snapshot does not guarantee the end of a pod at its stopAt";
        return Err(Refusal::new(words::NO_END, why));
    }
    let balance = snapshot
        .balance
        .ok_or_else(|| Refusal::new(words::NO_BALANCE, "no balance is verified"))?;
    Ok((snapshot, balance))
}

fn no_headroom(booked: u64, headroom: u64) -> Refusal {
    let why = format!("the lease books {booked} cents and the headroom is {headroom} cents");
    Refusal::new(words::NO_HEADROOM, why)
}

/// Nothing is asked of RunPod on `up` when the ceiling or permission leaves no cent on its own, or
/// when no open lease can free headroom: no transfer to a zero-cap provider.
fn cap_left(policy: &Policy, own: &Ledger) -> Result<(), Refusal> {
    let zero_issuer = wire::cap_room(&policy.limits, &Ledger::default()) == 0;
    let zero_static = own.open == 0 && wire::cap_room(&policy.limits, own) == 0;
    if zero_issuer || zero_static {
        return Err(Refusal::new(
            words::NO_HEADROOM,
            "the ceiling and the permission leave no headroom",
        ));
    }
    Ok(())
}

fn not_eligible(snapshot: &Snapshot, wanted: &Wanted) -> Refusal {
    let word = if wire::unpriced(&snapshot.catalogue, wanted) {
        words::UNPRICED
    } else {
        words::NO_CANDIDATE
    };
    Refusal::new(word, "no listing of RunPod's catalogue is eligible")
}

/// The quote: the first eligible candidate of what is asked, with `RentTerms.rate` per second in
/// cents rounded up (never 0). Logged via `VerbDecl::logged_in` so `up` recovers `disk_mib`.
fn quote(
    cx: &ActContext,
    _view: &dyn View,
    core: &dyn CoreCalls,
    ask: RentQuoteAsk,
) -> Result<Answer, Refusal> {
    let (policy, _package) = judged(cx, core)?;
    if policy.limits.owner_cents == 0 {
        return Err(no_headroom(0, 0));
    }
    let _cards = gpu_count(&ask.request)?;
    let (snapshot, _balance) = fresh(snapshot(core, &ask.account, None)?, cx.at)?;
    let classes = policy.classes.as_deref();
    let wanted = Wanted::of(&ask.class, &ask.region, classes, policy.rate_cents);
    let found = wire::candidates(&snapshot.catalogue, &wanted);
    let first = found
        .first()
        .ok_or_else(|| not_eligible(&snapshot, &wanted))?;
    let dearest = found
        .iter()
        .map(|listing| listing.cents)
        .max()
        .unwrap_or(first.cents);
    let scratch_gib = wire::scratch_gib(ask.request.disk_mib);
    let terms = RentTerms {
        class: first.class.clone(),
        region: first.region.clone(),
        rate: wire::rate_per_second(dearest, scratch_gib),
        startup_ms: wire::STARTUP_MS,
        teardown_ms: wire::TEARDOWN_MS,
        rounding_ms: 0,
        provider_ends_box: true,
        quoted_at: cx.at,
        kept_disk_rate: None,
    };
    answer(&terms, Batch::new())
}

/// The span from `quoted_at` to `ends_at`, in ms, when the run inside it (the span less startup
/// and teardown) is inside `run_min_ms..=run_max_ms`, and `ends_at` is ahead and inside the grant.
fn run_span(
    policy: &Policy,
    quoted_at: Moment,
    ends_at: Moment,
    now: Moment,
) -> Result<u64, Refusal> {
    let out = |why: String| Refusal::new(words::RUN_OUT_OF_BOUNDS, why);
    if ends_at.0 <= now.0 {
        return Err(out("the end has passed".into()));
    }
    if quoted_at.0 > now.0 {
        return Err(out("the quote moment is ahead of now".into()));
    }
    if policy.grant_until.is_some_and(|until| ends_at.0 > until) {
        return Err(Refusal::new(
            words::GRANT_ENDED,
            "the pod would outlast the issuer's grant",
        ));
    }
    let Some(span) = ends_at.0.checked_sub(quoted_at.0) else {
        return Err(out("the end precedes the quote".into()));
    };
    let Some(run) = span.checked_sub(wire::OVERHEAD_MS) else {
        return Err(out(format!(
            "{span} ms hold no run past startup and teardown"
        )));
    };
    if run == 0 && policy.run_min_ms != Some(0) {
        return Err(out(format!(
            "{span} ms hold no run past startup and teardown"
        )));
    }
    let short = policy.run_min_ms.is_some_and(|min| run < min);
    if short || policy.run_max_ms.is_some_and(|max| run > max) {
        return Err(out(format!(
            "a run of {run} ms is outside run_min_ms..=run_max_ms"
        )));
    }
    Ok(span)
}

fn ask_matches_class(asked: &str, class: &str) -> bool {
    let asked = asked.trim();
    asked.is_empty() || asked == "any" || asked.split(',').map(str::trim).any(|item| item == class)
}

fn ask_matches_region(asked: &str, region: &str) -> bool {
    let asked = asked.trim();
    asked.is_empty() || asked == "any" || asked == region
}

fn check_terms(ask: &RentUp, terms: &RentTerms) -> Result<(), Refusal> {
    if !ask_matches_class(&ask.class, &terms.class)
        || !ask_matches_region(&ask.region, &terms.region)
    {
        return Err(Refusal::new(
            words::TERMS_NOT_HANDED,
            "the start carries terms that do not match its class and region",
        ));
    }
    if !terms.provider_ends_box {
        let why = "the handed terms do not guarantee the end of a pod at its stopAt";
        return Err(Refusal::new(words::NO_END, why));
    }
    Ok(())
}

fn quote_matches(
    cx: &ActContext,
    row: &Row,
    ask: &RentUp,
    terms: &RentTerms,
) -> Option<RentQuoteAsk> {
    if row.kind != kinds::QUOTE_LOG || !row.place.is_inside(&cx.place) {
        return None;
    }
    let logged = row.read_in_form::<ReadLogged>().ok()?;
    if logged.verb != verbs::QUOTE || logged.at != terms.quoted_at {
        return None;
    }
    let quoted: RentQuoteAsk = read(&logged.asked, "quote log").ok()?;
    let ok = quoted.account == ask.account
        && ask_matches_class(&quoted.class, &terms.class)
        && ask_matches_region(&quoted.region, &terms.region)
        && gpu_count(&quoted.request).is_ok();
    ok.then_some(quoted)
}

/// Recovers the `RentQuoteAsk` recorded by `VerbDecl::logged_in` for `terms.quoted_at`.
fn find_quoted_ask(
    cx: &ActContext,
    view: &dyn View,
    ask: &RentUp,
    terms: &RentTerms,
) -> Result<(Vec<u8>, RentQuoteAsk), Refusal> {
    let mut matches: Vec<(Vec<u8>, RentQuoteAsk)> = view
        .scan(&kinds::QUOTE_LOG, b"")
        .into_iter()
        .filter_map(|(k, row)| quote_matches(cx, &row, ask, terms).map(|q| (k, q)))
        .collect();
    if matches.is_empty() {
        return Err(Refusal::new(
            words::TERMS_NOT_HANDED,
            "no recorded quote matches the handed terms",
        ));
    }
    if matches.len() == 1 {
        return Ok(matches.swap_remove(0));
    }
    let used: Vec<Vec<u8>> = leases(view)
        .into_iter()
        .filter_map(|(_, lease)| lease.quote_key)
        .collect();
    let fresh = |item: &(Vec<u8>, RentQuoteAsk)| !used.contains(&item.0);
    let exact = |item: &(Vec<u8>, RentQuoteAsk)| {
        item.1.class == terms.class && item.1.region == terms.region
    };
    let pos = matches
        .iter()
        .position(|m| fresh(m) && exact(m))
        .or_else(|| matches.iter().position(fresh))
        .or_else(|| matches.iter().position(exact))
        .unwrap_or(0);
    Ok(matches.swap_remove(pos))
}

/// The exact quoted `(class, region)` listing in the current snapshot and the dearest eligible
/// candidate across the quoted pool under the current policy. Never falls back to another row.
fn selected(
    policy: &Policy,
    terms: &RentTerms,
    quoted_ask: &RentQuoteAsk,
    snapshot: &Snapshot,
) -> Result<(Listing, u64), Refusal> {
    let classes = policy.classes.as_deref();
    let wanted = Wanted::of(
        &quoted_ask.class,
        &quoted_ask.region,
        classes,
        policy.rate_cents,
    );
    let found = wire::candidates(&snapshot.catalogue, &wanted);
    let exact_match = |l: &&Listing| l.class == terms.class && l.region == terms.region;
    let Some(listing) = found.iter().find(exact_match) else {
        let exact = Wanted::of(&terms.class, &terms.region, None, None);
        return Err(not_eligible(snapshot, &exact));
    };
    let dearest = found.iter().map(|l| l.cents).max().unwrap_or(listing.cents);
    Ok((listing.clone(), dearest))
}

/// Up: one key makes at most one pod. A lease of the key that stands is followed, never made
/// again; else the policy, the counts, the terms, the recorded quote, the run, RunPod's snapshot
/// and the headroom are judged, the create is journalled with the lease, and the guard is armed.
fn up(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    ask: RentUp,
) -> Result<Answer, Refusal> {
    if let Some((row, lease)) = lease_of(cx, view, &ask.account, &ask.key) {
        return again(core, row, lease);
    }
    let (policy, package) = judged(cx, core)?;
    let own = ledger(view);
    static_admitted(cx, &own)?;
    cap_left(&policy, &own)?;
    let terms = ask
        .terms
        .as_ref()
        .ok_or_else(|| Refusal::new(words::TERMS_NOT_HANDED, "the start carries no quote terms"))?;
    check_terms(&ask, terms)?;
    let (quote_key, quoted_ask) = find_quoted_ask(cx, view, &ask, terms)?;
    let cards = gpu_count(&quoted_ask.request)?;
    let scratch_gib = wire::scratch_gib(quoted_ask.request.disk_mib);
    let span = run_span(&policy, terms.quoted_at, ask.ends_at, cx.at)?;
    let (snapshot, balance) = fresh(snapshot(core, &ask.account, None)?, cx.at)?;
    let (own, updates, disarmed) = settled_leases(cx, view, &ask.account, &snapshot)?;
    admitted(cx, &own)?;
    if snapshot
        .pod(&ask.account.to_hex(), &ask.key.to_hex(), None)
        .is_some()
    {
        return Err(Refusal::new(
            words::TOO_MANY_NEW,
            "RunPod already lists a pod for this key",
        ));
    }
    let (listing, dearest) = selected(&policy, terms, &quoted_ask, &snapshot)?;
    let opening = wire::opening(dearest, scratch_gib, span);
    let booked = wire::booked(opening);
    let headroom = wire::headroom(&policy.limits, balance, &own);
    if booked > headroom {
        return Err(no_headroom(booked, headroom));
    }
    let lease = LeaseRow {
        account: ask.account,
        key: ask.key,
        class: listing.class,
        region: listing.region,
        listed: listing.cents,
        priced: dearest,
        stop_at: ask.ends_at.0,
        opening,
        booked,
        measured: None,
        // Never stored as it is: `create` sets it to the journalled request's id.
        create: ask.key,
        end: None,
        ended_resource: None,
        resource: None,
        gone: false,
        stop: false,
        open: true,
        quote_key: Some(quote_key),
    };
    create(
        cx,
        core,
        &package,
        cards,
        scratch_gib,
        lease,
        updates,
        disarmed,
    )
}

/// Journals the paid POST under RunPod's idempotency key, with the lease that books it, and arms
/// the guard within 30 s.
#[allow(clippy::too_many_arguments)]
fn create(
    cx: &ActContext,
    core: &dyn CoreCalls,
    package: &str,
    cards: u64,
    scratch_gib: u64,
    mut lease: LeaseRow,
    updates: Batch,
    disarmed: Vec<RowKey>,
) -> Result<Answer, Refusal> {
    let ask = Create {
        account: lease.account.to_hex(),
        key: lease.key.to_hex(),
        class: lease.class.clone(),
        region: lease.region.clone(),
        stop_at: lease.stop_at,
        package: package.to_string(),
        gpu_count: cards,
        scratch_gib,
        stream: true,
    };
    let request = wire::create(&ask);
    let encoded = request.encode();
    no_secret(core, &encoded)?;
    let call = PortCall::new(ports::PROVIDER, ports::CREATE);
    let sent = core.call_port(&call, &encoded, None).journalled()?;
    lease.create = request_id(&sent.act, sent.number);
    let key = lease_key(&lease.account, &lease.key);
    let draft = Draft::in_form(key.clone(), kinds::LEASE, cx.place, &lease);
    let draft = draft.map_err(|_| unreadable("the lease"))?;
    let batch = updates.expect(key.clone(), Expected::Absent).put(draft);
    let mut out = answer(&RentState::Asked, batch)?.arming(
        verbs::GUARD,
        key,
        next_guard_due(cx.at.0, lease.stop_at),
    );
    for done_key in disarmed {
        out = out.disarming(verbs::GUARD, done_key);
    }
    Ok(out)
}

/// The pod RunPod lists for the lease's key (and stored id, once known).
fn pod_of<'a>(lease: &LeaseRow, snapshot: &'a Snapshot) -> Option<&'a Pod> {
    let (account, key) = (lease.account.to_hex(), lease.key.to_hex());
    snapshot.pod(&account, &key, lease.resource.as_deref())
}

/// The lease as RunPod's snapshot leaves it: adopts the key's pod id when listed; marks `gone` once
/// a seen pod disappears from `pods`; measures the bill unclamped only once gone, then closes it.
fn settle(mut lease: LeaseRow, snapshot: &Snapshot) -> LeaseRow {
    if lease.measured.is_some() {
        lease.open = false;
        return lease;
    }
    match pod_of(&lease, snapshot).map(|pod| pod.id.clone()) {
        Some(id) => {
            lease.resource = Some(id);
            lease.gone = false;
        }
        None if lease.resource.is_some() => {
            lease.gone = true;
        }
        None => {}
    }
    if lease.gone
        && let Some(cents) = lease.resource.as_deref().and_then(|id| snapshot.bill(id))
    {
        lease.measured = Some(cents);
        lease.open = false;
    }
    lease
}

/// What the port answers of a settled lease.
fn state_of(lease: &LeaseRow, snapshot: &Snapshot) -> RentState {
    if lease.gone || !lease.open {
        let billed_ms = lease.resource.is_none().then_some(0);
        return RentState::Gone { billed_ms };
    }
    match pod_of(lease, snapshot) {
        Some(pod) => RentState::Up {
            resource: pod.id.clone(),
            rate: if pod.rate > 0 { pod.rate } else { lease.listed },
            machine: None,
        },
        None => RentState::CannotTell,
    }
}

/// Up for a key whose lease stands: correlates by `(account, key)` and stored id without ever
/// issuing a duplicate POST or advancing to another candidate.
fn again(core: &dyn CoreCalls, row: Row, lease: LeaseRow) -> Result<Answer, Refusal> {
    if lease.measured.is_some() {
        return answer(&state_of(&lease, &Snapshot::default()), Batch::new());
    }
    let snapshot = snapshot(core, &lease.account, Some(&lease.key))?;
    let settled = settle(lease.clone(), &snapshot);
    let out = answer(
        &state_of(&settled, &snapshot),
        rewrite(&row, &lease, &settled)?,
    )?;
    if settled.measured.is_some() {
        let key = lease_key(&settled.account, &settled.key);
        return Ok(out.disarming(verbs::GUARD, key));
    }
    Ok(out)
}

/// Journals the end of a pod: RunPod's DELETE of it, looked up by the lease's key if it ends
/// unknown.
fn end(core: &dyn CoreCalls, pod: &Pod, lease: &LeaseRow) -> Result<Id, Refusal> {
    let request = wire::end(&pod.id, &lease.account.to_hex(), &lease.key.to_hex());
    let request = request.ok_or_else(|| unreadable("RunPod's id of the pod"))?;
    let encoded = request.encode();
    no_secret(core, &encoded)?;
    let call = PortCall::new(ports::PROVIDER, ports::END);
    let sent = core.call_port(&call, &encoded, None).journalled()?;
    Ok(request_id(&sent.act, sent.number))
}

fn send_end_once(core: &dyn CoreCalls, pod: &Pod, lease: &mut LeaseRow) -> Result<(), Refusal> {
    let already = lease.end.is_some() || lease.ended_resource.as_deref() == Some(pod.id.as_str());
    if !already {
        lease.end = Some(end(core, pod, lease)?);
        lease.ended_resource = Some(pod.id.clone());
    }
    Ok(())
}

/// Down: sends at most one DELETE for a pod listed in the same act's snapshot; answers `Gone` only
/// once the pod is gone from `pods`, and answers from the stored row with no sends once measured.
fn down(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    ask: RentDown,
) -> Result<Answer, Refusal> {
    let Some((row, lease)) = lease_of(cx, view, &ask.account, &ask.key) else {
        let state = if ask.up_told == Some(false) {
            RentState::NotThere
        } else {
            RentState::CannotTell
        };
        return answer(&state, Batch::new());
    };
    if lease.measured.is_some() {
        return answer(&state_of(&lease, &Snapshot::default()), Batch::new());
    }
    let snapshot = snapshot(core, &lease.account, Some(&lease.key))?;
    let mut settled = settle(lease.clone(), &snapshot);
    if settled.measured.is_some() {
        let out = answer(
            &state_of(&settled, &snapshot),
            rewrite(&row, &lease, &settled)?,
        )?;
        let key = lease_key(&settled.account, &settled.key);
        return Ok(out.disarming(verbs::GUARD, key));
    }
    if settled.gone {
        return answer(
            &RentState::Gone { billed_ms: None },
            rewrite(&row, &lease, &settled)?,
        );
    }
    settled.stop = true;
    if let Some(pod) = pod_of(&settled, &snapshot) {
        send_end_once(core, pod, &mut settled)?;
    }
    answer(&RentState::Asked, rewrite(&row, &lease, &settled)?)
}

/// LookUp: correlates the pod of a key, stores its id once seen, and once measured answers from
/// the stored row with no sends.
fn look_up(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    ask: RentLookUp,
) -> Result<Answer, Refusal> {
    let Some((row, lease)) = lease_of(cx, view, &ask.account, &ask.key) else {
        let state = if ask.up_told == Some(false) {
            RentState::NotThere
        } else {
            RentState::CannotTell
        };
        return answer(&state, Batch::new());
    };
    if lease.measured.is_some() {
        return answer(&state_of(&lease, &Snapshot::default()), Batch::new());
    }
    let snapshot = snapshot(core, &lease.account, Some(&lease.key))?;
    let settled = settle(lease.clone(), &snapshot);
    let out = answer(
        &state_of(&settled, &snapshot),
        rewrite(&row, &lease, &settled)?,
    )?;
    if settled.measured.is_some() {
        let key = lease_key(&settled.account, &settled.key);
        return Ok(out.disarming(verbs::GUARD, key));
    }
    Ok(out)
}

/// RunPod's wire proves creation by a matching pod id. It has no refusal that proves the
/// absence of a pod, so only a refusal before the send can release the booking.
fn told_create(lease: &mut LeaseRow, outcome: &OutsideOutcome) -> UpTold {
    let doubt = || (false, true, words::CREATE_NOT_CONFIRMED.to_string());
    let (sent, not_confirmed, word) = match outcome {
        OutsideOutcome::Sent { answer } => {
            let (account, post_key) = (lease.account.to_hex(), lease.key.to_hex());
            let made =
                FarAnswer::read(answer).and_then(|far| wire::created(&far, &account, &post_key));
            if let Some(resource) = made {
                lease.resource = Some(resource);
                (true, false, String::new())
            } else {
                doubt()
            }
        }
        OutsideOutcome::Failed { word } if word == &FAR_SIDE_ANSWERED_4XX => {
            (false, true, word.to_string())
        }
        OutsideOutcome::Failed { word } => (false, false, word.to_string()),
        OutsideOutcome::NotConfirmed => doubt(),
    };
    UpTold {
        key: lease.key,
        sent,
        word,
        not_confirmed,
    }
}

/// Records the outcome of a create or end request on its lease row. Never sends a second DELETE
/// after an accepted or unconfirmed DELETE, and never marks a pod gone on `{accepted: true}`.
fn outcome(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    told: OutcomeTold,
) -> Result<Answer, Refusal> {
    let id = request_id(&told.act, told.request);
    let ours = |(row, lease): &(Row, LeaseRow)| {
        row.place.is_inside(&cx.place) && (lease.create == id || lease.end == Some(id))
    };
    let Some((row, lease)) = leases(view).into_iter().find(ours) else {
        return answer(&(), Batch::new());
    };
    let key = lease_key(&lease.account, &lease.key);
    let mut settled = lease.clone();
    let mut disarm = false;
    if settled.create == id {
        let up = told_create(&mut settled, &told.outcome);
        let call = PortCall::new(rent::PORT, rent::UP_TOLD).filled_by(rent::OFFERER);
        core.call_port(&call, &encode(&up), None).answered()?;
        if !up.sent && !up.not_confirmed {
            settled.open = false;
            settled.gone = true;
            settled.measured = Some(0);
            disarm = true;
        }
    } else {
        settled.end = None;
        if matches!(told.outcome, OutsideOutcome::Failed { .. }) {
            settled.ended_resource = None;
        }
    }
    let out = answer(&(), rewrite(&row, &lease, &settled)?)?;
    Ok(if disarm {
        out.disarming(verbs::GUARD, key)
    } else {
        out
    })
}

/// The guard, the pack's own firing for one lease. Stops a pod at or after `stopAt`, one a Down
/// asked to end, or one billed above `listed * 1.05 + 1` cents/h (sending at most one DELETE).
/// Re-arms within 30 s on each firing until the bill is measured, then disarms.
fn guard(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    input: &[u8],
) -> Result<Answer, Refusal> {
    if !cx.is_own_act_of(&PACK) {
        let why = "only the pack's own firing runs the guard";
        return Err(Refusal::new(words::JOB_ONLY, why));
    }
    let key = armed_about(input)?;
    let Some((row, lease)) = own_lease(cx, view, &key) else {
        return Ok(answer(&(), Batch::new())?.disarming(verbs::GUARD, key));
    };
    if lease.measured.is_some() {
        return Ok(answer(&(), Batch::new())?.disarming(verbs::GUARD, key));
    }
    let now = cx.at.0;
    let Ok(snapshot) = snapshot(core, &lease.account, Some(&lease.key)) else {
        return Ok(answer(&(), Batch::new())?.arming(
            verbs::GUARD,
            key,
            next_guard_due(now, lease.stop_at),
        ));
    };
    let mut settled = settle(lease.clone(), &snapshot);
    if settled.measured.is_some() {
        return Ok(answer(&(), rewrite(&row, &lease, &settled)?)?.disarming(verbs::GUARD, key));
    }
    if !settled.gone
        && let Some(pod) = pod_of(&settled, &snapshot)
    {
        let over = wire::overpriced(settled.listed, pod.rate);
        if now >= settled.stop_at || settled.stop || over {
            settled.stop = true;
            send_end_once(core, pod, &mut settled)?;
        }
    }
    Ok(answer(&(), rewrite(&row, &lease, &settled)?)?.arming(
        verbs::GUARD,
        key,
        next_guard_due(now, settled.stop_at),
    ))
}

fn live_lease(core: &dyn CoreCalls, lease: LeaseRow) -> LeaseRow {
    if lease.measured.is_some() {
        return lease;
    }
    match snapshot(core, &lease.account, Some(&lease.key)) {
        Ok(snap) => settle(lease, &snap),
        Err(_) => lease,
    }
}

/// The statement of one lease, asked by gpu-jobs' look-up form (`key`, `account`): opening,
/// booked and measured apart, and the dearest eligible listed rate priced.
fn statement(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &[u8],
) -> Result<Answer, Refusal> {
    let ask: RentLookUp =
        rent::read_whole(args).ok_or_else(|| unreadable("the statement's ask"))?;
    let (_, lease) = lease_of(cx, view, &ask.account, &ask.key)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_LEASE, "no lease of that key"))?;
    let lease = live_lease(core, lease);
    let shown = Statement {
        opening: lease.opening,
        booked: lease.booked,
        measured: lease.measured,
        priced: lease.priced,
    };
    answer(&shown, Batch::new())
}

impl CompiledBody for RunpodBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // The guard takes the core's frame of its lease, read by `armed_about`.
        if name == &verbs::GUARD {
            return guard(cx, view, core, input);
        }
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name);
        let no_verb = || Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no verb {name}"));
        let args = read_input(verb.ok_or_else(no_verb)?, &cx.place, input)?.args;
        let start = || rent::read_whole(&args).ok_or_else(|| unreadable("the start's ask"));
        let end_ask = || rent::read_whole(&args).ok_or_else(|| unreadable("the end's ask"));
        let look = || rent::read_whole(&args).ok_or_else(|| unreadable("the look-up's ask"));
        match name {
            n if n == &verbs::QUOTE => quote(cx, view, core, read(&args, "the quote's ask")?),
            n if n == &verbs::UP => up(cx, view, core, start()?),
            n if n == &verbs::DOWN => down(cx, view, core, end_ask()?),
            n if n == &verbs::LOOK_UP => look_up(cx, view, core, look()?),
            n if n == &verbs::OUTCOME => outcome(cx, view, core, read(&args, "the outcome told")?),
            n if n == &verbs::STATEMENT => statement(cx, view, core, &args),
            _ => Err(no_verb()),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    /// The look-up of a create or an end is RunPod's snapshot of the lease's key: the key's pod
    /// listed is a create taken and an end not; a snapshot without it is an end taken and a create
    /// not there; else nobody can tell.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        match operation {
            op if op == &ports::CREATE => wire::create_looked_up(answer),
            op if op == &ports::END => wire::end_looked_up(answer),
            _ => LookUpVerdict::CannotTell,
        }
    }
}
