//! The requests to the stand-in and the reading of its answers, as pure functions.

use crate::purposes;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::label;
use forms_compute::rent::{
    BoxObs, BoxPhase, ComputeOffer, ExecAsk, ExecSeen, ExecState, FundReading, MeterPage,
    PostingObs, VolumeObs,
};
use forms_compute::{BillUnit, BillUnitClass, CashRisk, Switch, V1};
use serde_json::{Value, json};

pub const HOST: &str = "compute.example.invalid";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(HOST, "GET", "/v1/quote", RequestClass::Read),
        shape(HOST, "GET", "/v1/meter", RequestClass::Read),
        shape(HOST, "GET", "/v1/boxes", RequestClass::Read),
        shape(HOST, "GET", "/v1/boxes/*", RequestClass::Read),
        shape(HOST, "GET", "/v1/boxes/*/exec/*", RequestClass::Read),
        shape(HOST, "GET", "/v1/ends/*", RequestClass::Read),
        shape(HOST, "POST", "/v1/boxes", RequestClass::Pay),
        shape(HOST, "POST", "/v1/boxes/*/stop", RequestClass::Write),
        shape(HOST, "POST", "/v1/boxes/*/exec", RequestClass::Write),
        shape(HOST, "DELETE", "/v1/boxes/*", RequestClass::Destructive),
        shape(HOST, "DELETE", "/v1/volumes/*", RequestClass::Destructive),
    ];
    RequestTable { shapes }
}

/// Where the account's key may be sent.
pub fn destination() -> Destination {
    Destination {
        host: HOST.into(),
        subdomains: false,
    }
}

fn request(method: &str, path: String, query: Vec<(String, String)>) -> RequestFrame {
    RequestFrame {
        host: HOST.into(),
        method: method.into(),
        path,
        query,
        ..RequestFrame::default()
    }
}

fn get(path: impl Into<String>, query: &[(&str, &str)]) -> RequestFrame {
    let pair = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
    request("GET", path.into(), query.iter().map(pair).collect())
}

/// A request that changes something, and the question that tells what became of it. Each says its own key, in its body
/// or its query: the header `Idempotency-Key` is the host's, which writes the act's id there.
fn change(method: &str, path: String, asked: String, body: Option<Value>) -> RequestFrame {
    let mut frame = request(method, path, Vec::new());
    if let Some(body) = body {
        frame.headers = vec![("Content-Type".into(), "application/json".into())];
        frame.body = body.to_string().into_bytes();
    }
    frame.look_up = Some(LookUpFrame {
        method: "GET".into(),
        path: asked,
        ..LookUpFrame::default()
    });
    frame
}

/// An end: of one id, for the same thing, however often it is asked for.
fn end(method: &str, path: String, op_id: &Id) -> RequestFrame {
    let key = op_id.to_hex();
    let mut frame = change(method, path, format!("/v1/ends/{key}"), None);
    frame.query = vec![("op".into(), key)];
    frame
}

pub fn quote(class: &str, region: &str) -> RequestFrame {
    get("/v1/quote", &[("class", class), ("region", region)])
}

/// The boxes of one name.
pub fn boxes(name: &str) -> RequestFrame {
    get("/v1/boxes", &[("name", name)])
}

/// One box, by its id or its name.
pub fn one_box(id: &str) -> RequestFrame {
    get(format!("/v1/boxes/{id}"), &[])
}

/// How a box ended, or that none of the name was ever made.
pub fn ended(name: &str) -> RequestFrame {
    get(format!("/v1/ends/{name}"), &[])
}

pub fn meter(since: Moment, after: u64, cursor: &str) -> RequestFrame {
    let (since, after) = (since.0.to_string(), after.to_string());
    get(
        "/v1/meter",
        &[("since", &since), ("after", &after), ("cursor", cursor)],
    )
}

/// The paid create: a box that the service itself ends after `run_ms`.
pub fn create(name: &str, tag: &str, offer: &ComputeOffer, run_ms: u64) -> RequestFrame {
    let body = json!({
        "name": name,
        "labels": { label::VAULT: tag, label::LEASE: name },
        "class": offer.class,
        "region": offer.region,
        "run_ms": run_ms,
        "network": "none",
    });
    change(
        "POST",
        "/v1/boxes".into(),
        format!("/v1/boxes/{name}"),
        Some(body),
    )
}

pub fn stop(id: &str, op_id: &Id) -> RequestFrame {
    end("POST", format!("/v1/boxes/{id}/stop"), op_id)
}

pub fn delete_box(id: &str, incarnation: &str, op_id: &Id) -> RequestFrame {
    let mut frame = end("DELETE", format!("/v1/boxes/{id}"), op_id);
    let same = ("incarnation".into(), incarnation.into());
    frame.query.push(same);
    frame
}

pub fn delete_volume(id: &str, op_id: &Id) -> RequestFrame {
    end("DELETE", format!("/v1/volumes/{id}"), op_id)
}

pub fn exec(ask: &ExecAsk) -> RequestFrame {
    let (id, key) = (&ask.resource.id, ask.op_id.to_hex());
    let body = json!({
        "id": key,
        "command": ask.command,
        "cwd": ask.cwd,
        "timeout_ms": ask.timeout_ms,
    });
    let asked = format!("/v1/boxes/{id}/exec/{key}");
    change("POST", format!("/v1/boxes/{id}/exec"), asked, Some(body))
}

pub fn exec_read(id: &str, exec_id: &Id) -> RequestFrame {
    get(format!("/v1/boxes/{id}/exec/{}", exec_id.to_hex()), &[])
}

// ---- The answers. Each reads whole or is none: a missing or a wrong field is never taken for nothing. ----

fn body(far: &FarAnswer) -> Option<Value> {
    (200..300).contains(&far.status).then_some(())?;
    serde_json::from_slice(&far.body).ok()
}

fn text(value: &Value, field: &str) -> Option<String> {
    value.get(field)?.as_str().map(str::to_owned)
}

fn number(value: &Value, field: &str) -> Option<u64> {
    value.get(field)?.as_u64()
}

fn at(value: &Value, field: &str) -> Option<Moment> {
    number(value, field).map(Moment)
}

/// A field that may say `null`, and may not be absent.
fn maybe<T>(
    value: &Value,
    field: &str,
    read: impl Fn(&Value, &str) -> Option<T>,
) -> Option<Option<T>> {
    match value.get(field)? {
        Value::Null => Some(None),
        _ => read(value, field).map(Some),
    }
}

fn each<T>(value: &Value, field: &str, read: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value.get(field)?.as_array()?.iter().map(read).collect()
}

fn cash(value: &Value) -> CashRisk {
    match value.get("cash").and_then(Value::as_str) {
        Some("impossible") => CashRisk::Impossible,
        Some("possible") => CashRisk::Possible,
        _ => CashRisk::Unknown,
    }
}

/// One listing of the service's price list, in millionths of the unit asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub class: String,
    pub region: String,
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub per_hour: u64,
    pub disk_per_hour: u64,
    pub rounding_ms: u64,
    pub startup_ms: u64,
    pub teardown_ms: u64,
    pub expires: Moment,
    pub cash: CashRisk,
    /// The digest of the listing itself.
    pub tariff: Id,
}

pub struct Offers {
    pub as_of: Moment,
    pub offers: Vec<Listed>,
}

pub fn listed(far: &FarAnswer) -> Option<Offers> {
    let value = body(far)?;
    let one = |one: &Value| {
        Some(Listed {
            class: text(one, "class")?,
            region: text(one, "region")?,
            threads: u32::try_from(number(one, "threads")?).ok()?,
            memory_mib: number(one, "memory_mib")?,
            disk_mib: number(one, "disk_mib")?,
            per_hour: number(one, "per_hour")?,
            disk_per_hour: number(one, "disk_per_hour")?,
            rounding_ms: number(one, "rounding_ms")?,
            startup_ms: number(one, "startup_ms")?,
            teardown_ms: number(one, "teardown_ms")?,
            expires: at(one, "expires")?,
            cash: cash(one),
            tariff: Id::of(purposes::EVIDENCE, &[one.to_string().as_bytes()]),
        })
    };
    Some(Offers {
        as_of: at(&value, "as_of")?,
        offers: each(&value, "offers", one)?,
    })
}

/// A box as the service shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxSeen {
    pub id: String,
    pub incarnation: String,
    pub vault_tag: String,
    pub lease_tag: String,
    pub class: String,
    pub region: String,
    pub phase: BoxPhase,
    pub address: String,
    pub created: Option<Moment>,
    /// Since when it is in its phase.
    pub since: Option<Moment>,
    pub last_used: Option<Moment>,
}

fn tags(value: &Value) -> Option<(String, String)> {
    let labels = value.get("labels")?;
    let tag = |name: &str| text(labels, name).unwrap_or_default();
    Some((tag(label::VAULT), tag(label::LEASE)))
}

fn a_box(value: &Value) -> Option<BoxSeen> {
    let (vault_tag, lease_tag) = tags(value)?;
    Some(BoxSeen {
        id: text(value, "id")?,
        incarnation: text(value, "incarnation")?,
        vault_tag,
        lease_tag,
        class: text(value, "class")?,
        region: text(value, "region")?,
        phase: match value.get("phase")?.as_str()? {
            "starting" => BoxPhase::Starting,
            "running" => BoxPhase::Running,
            "stopped" => BoxPhase::Stopped,
            "deleting" => BoxPhase::Deleting,
            _ => BoxPhase::Unknown,
        },
        address: text(value, "address")?,
        created: maybe(value, "created", at)?,
        since: maybe(value, "since", at)?,
        last_used: maybe(value, "last_used", at)?,
    })
}

pub fn box_seen(far: &FarAnswer) -> Option<BoxSeen> {
    a_box(&body(far)?)
}

pub struct Boxes {
    pub as_of: Moment,
    pub whole: bool,
    pub boxes: Vec<BoxSeen>,
}

pub fn boxes_seen(far: &FarAnswer) -> Option<Boxes> {
    let value = body(far)?;
    Some(Boxes {
        as_of: at(&value, "as_of")?,
        whole: value.get("whole")?.as_bool()?,
        boxes: each(&value, "boxes", a_box)?,
    })
}

/// What the service answered a create it took.
pub enum Made {
    Box(BoxSeen),
    /// It says in so many words that it made nothing and will make nothing.
    Refused,
}

pub fn made(far: &FarAnswer) -> Option<Made> {
    let value = body(far)?;
    if value.get("refused").and_then(Value::as_bool) == Some(true) {
        return Some(Made::Refused);
    }
    a_box(&value).map(Made::Box)
}

/// When a box ended, and how long it was billed for.
pub fn end_seen(far: &FarAnswer) -> Option<(Moment, u64)> {
    let value = body(far)?;
    Some((at(&value, "at")?, number(&value, "billed_ms")?))
}

/// The service says that nothing of the name was made and that nothing will be: a 404 alone does not say it.
pub fn surely_never(far: &FarAnswer) -> bool {
    let says = |value: Value| value.get("never").and_then(Value::as_bool) == Some(true);
    far.status == 404 && serde_json::from_slice(&far.body).is_ok_and(says)
}

pub fn exec_seen(far: &FarAnswer, exec_id: Id, from: u64, len: u64) -> Option<ExecSeen> {
    let value = body(far)?;
    let out = text(&value, "out")?.into_bytes();
    let (out_len, end) = (out.len() as u64, from.saturating_add(len));
    let place = |at: u64| usize::try_from(at.min(out_len)).unwrap_or(out.len());
    Some(ExecSeen {
        v: V1,
        exec_id,
        state: match value.get("state")?.as_str()? {
            "running" => ExecState::Running,
            "exited" => ExecState::Exited,
            "timed_out" => ExecState::TimedOut,
            _ => ExecState::CannotTell,
        },
        exit: match value.get("exit")? {
            Value::Null => None,
            code => Some(i32::try_from(code.as_i64()?).ok()?),
        },
        took_ms: maybe(&value, "took_ms", number)?,
        from,
        out: out[place(from)..place(end)].to_vec(),
        out_len,
    })
}

fn unit(value: &Value) -> Option<BillUnit> {
    Some(BillUnit {
        class: match value.get("unit_class")?.as_str()? {
            "credit" => BillUnitClass::Credit,
            "seconds" => BillUnitClass::ComputeSeconds,
            "cash" => BillUnitClass::Cash,
            _ => return None,
        },
        name: Name::parse(value.get("unit")?.as_str()?).ok()?,
    })
}

pub fn meter_page(far: &FarAnswer, evidence: Id) -> Option<MeterPage> {
    let value = body(far)?;
    let fund = |one: &Value| {
        Some(FundReading {
            tranche: text(one, "tranche")?,
            unit: unit(one)?,
            granted: maybe(one, "granted", number)?,
            remaining: maybe(one, "remaining", number)?,
            drain_order: u16::try_from(number(one, "drain_order")?).ok()?,
            ends_at: maybe(one, "ends_at", at)?,
        })
    };
    let posting = |one: &Value| {
        Some(PostingObs {
            id: text(one, "id")?,
            lease_tag: text(one, "lease")?,
            unit: unit(one)?,
            amount: number(one, "amount")?,
            at: at(one, "at")?,
            settled: one.get("settled")?.as_bool()?,
        })
    };
    let volume = |one: &Value| {
        let (vault_tag, lease_tag) = tags(one)?;
        Some(VolumeObs {
            id: text(one, "id")?,
            incarnation: text(one, "incarnation")?,
            vault_tag,
            lease_tag,
            bytes: number(one, "bytes")?,
            bytes_max: maybe(one, "bytes_max", number)?,
            mounted: maybe(one, "mounted", |v, f| v.get(f)?.as_bool())?,
            scratch: one.get("scratch")?.as_bool()?,
            created_at: maybe(one, "created", at)?,
            last_used_at: maybe(one, "last_used", at)?,
        })
    };
    let a_box = |one: &Value| {
        let one = a_box(one)?;
        Some(BoxObs {
            id: one.id,
            incarnation: one.incarnation,
            vault_tag: one.vault_tag,
            lease_tag: one.lease_tag,
            class: one.class,
            region: one.region,
            phase: one.phase,
            created_at: one.created,
            last_activity: one.last_used,
        })
    };
    Some(MeterPage {
        v: V1,
        sequence: number(&value, "sequence")?,
        as_of: at(&value, "as_of")?,
        through: at(&value, "through")?,
        funds: each(&value, "funds", fund)?,
        postings: each(&value, "postings", posting)?,
        quota: Vec::new(),
        boxes: each(&value, "boxes", a_box)?,
        volumes: each(&value, "volumes", volume)?,
        flags: Vec::new(),
        cash: cash(&value),
        auto_top_up: match value.get("auto_top_up").and_then(Value::as_bool) {
            Some(true) => Switch::On,
            Some(false) => Switch::Off,
            None => Switch::Unknown,
        },
        tariff: Id::of(purposes::EVIDENCE, &[text(&value, "tariff")?.as_bytes()]),
        whole: value.get("whole")?.as_bool()?,
        next: maybe(&value, "next", text)?,
        evidence,
    })
}
