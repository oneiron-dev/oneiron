//! The requests to the control app in a Modal workspace and the reading of its answers, as pure functions.

use crate::forms::Reserved;
use crate::guard;
use crate::price::{self, GPUS, Size, Tariff};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ContentHash, FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::{label, moment, money};
use forms_compute::names::unit;
use forms_compute::rent::{BoxObs, BoxPhase, ExecSeen, ExecState, PostingObs, Up, VolumeObs};
use forms_compute::{BillUnit, BillUnitClass, NetworkEgress, V1, VolumeMount};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Every request goes to the address the account's kept login is bound to: each workspace has its own.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class| RequestShape {
        host: RequestShape::BOUND_LOGIN_DESTINATION.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape("GET", "/v1/version", RequestClass::Read),
        shape("GET", "/v1/meter", RequestClass::Read),
        shape("GET", "/v1/tariff", RequestClass::Read),
        shape("GET", "/v1/sandboxes/*", RequestClass::Read),
        shape("GET", "/v1/sandboxes/*/exec/*", RequestClass::Read),
        shape("POST", "/v1/sandboxes", RequestClass::Pay),
        shape("POST", "/v1/sandboxes/*/exec", RequestClass::Write),
        shape("DELETE", "/v1/sandboxes/*", RequestClass::Destructive),
        shape("DELETE", "/v1/volumes/*", RequestClass::Destructive),
    ];
    RequestTable { shapes }
}

/// The address of the control app of a workspace, as Modal gives it to the app's label.
pub fn host(workspace: &str) -> String {
    format!("{workspace}--oneiron-ctl-api.modal.run")
}

/// A request without its host: that is the workspace's, which the account's row names.
pub fn request(method: &str, path: impl Into<String>) -> RequestFrame {
    RequestFrame {
        method: method.into(),
        path: path.into(),
        ..RequestFrame::default()
    }
}

/// A request that changes something, and the question that tells what became of it. The header `Idempotency-Key` is
/// the host's.
fn change(method: &str, path: String, asked_by: String, body: Option<Value>) -> RequestFrame {
    let typed = || ("Content-Type".into(), "application/json".into());
    RequestFrame {
        look_up: Some(LookUpFrame {
            method: "GET".into(),
            path: asked_by,
            ..LookUpFrame::default()
        }),
        headers: body.iter().map(|_| typed()).collect(),
        body: body.map_or_else(Vec::new, |body| body.to_string().into_bytes()),
        ..request(method, path)
    }
}

pub fn meter(since: Moment) -> Option<RequestFrame> {
    Some(RequestFrame {
        query: vec![("since".into(), moment::write(since)?)],
        ..request("GET", "/v1/meter")
    })
}

fn sandbox_path(key: &Id) -> String {
    format!("/v1/sandboxes/{}", label::key_label(key))
}

/// What became of the create of a key.
pub fn sandbox(key: &Id) -> RequestFrame {
    request("GET", sandbox_path(key))
}

/// The name of a scratch volume: it follows from its key, so that a volume is made once. A name at Modal has less than
/// 64 characters.
pub fn volume_name(volume: &Id) -> String {
    let mut name = label::key_label(volume);
    name.truncate(40);
    format!("oneiron-scratch-{name}")
}

/// The name of a scratch volume and the bytes it may grow to from nothing.
pub fn growth(one: &VolumeMount) -> Option<(String, u64)> {
    let bytes = one.write_growth_mib.checked_mul(1 << 20)?;
    Some((volume_name(&one.volume), bytes))
}

/// The paid create: a box that Modal ends at its time, with its labels and its volumes in the one call. It is for the
/// one control app this pack carries: another one does nothing for it. Before it makes a volume the app adds up again
/// what stands, what is `pending` and what is asked for, and it makes nothing after the offer's last moment.
pub fn create(
    ask: &Up,
    tag: &str,
    size: &Size,
    owner_cap_bytes: u64,
    pending: &BTreeMap<String, u64>,
) -> Option<RequestFrame> {
    let ext = &ask.spec.ext;
    let volume = |one: &VolumeMount| {
        let (name, bytes) = growth(one)?;
        Some(json!({ "name": name, "path": one.target, "create": true, "growth_bytes": bytes }))
    };
    let volumes: Option<Vec<Value>> = ext.volume_mounts.iter().map(volume).collect();
    let body = json!({
        "expected_ctl_digest": control_app(),
        "key": label::key_label(&ask.create_key),
        "vault": tag,
        "image": ext.image,
        "cpu": size.vcpus,
        "memory_mib": size.memory_mib,
        "gpu": size.gpu,
        "timeout_s": price::timeout_s(ext.run_ms)?,
        "idle_timeout_s": guard::IDLE_S,
        "accept_by": moment::write(ask.offer.latest_accept)?,
        "volumes": volumes?,
        "owner_cap_bytes": owner_cap_bytes,
        "margin_bytes": guard::UNSEEN_MARGIN_BYTES,
        "pending_bytes": pending,
        "block_network": ext.network_egress == NetworkEgress::None,
        "cidr_allowlist": null,
    });
    let asked_by = sandbox_path(&ask.create_key);
    Some(change("POST", "/v1/sandboxes".into(), asked_by, Some(body)))
}

pub fn delete_sandbox(key: &Id) -> RequestFrame {
    change("DELETE", sandbox_path(key), sandbox_path(key), None)
}

/// The end of the one volume that Modal gave this id. What tells of it is the meter, which lists every one.
pub fn delete_volume(name: &str, incarnation: &str, since: Moment) -> Option<RequestFrame> {
    let path = format!("/v1/volumes/{name}");
    let mut request = change("DELETE", path, "/v1/meter".into(), None);
    request.look_up.as_mut()?.query = meter(since)?.query;
    request.query = vec![("incarnation".into(), incarnation.into())];
    Some(request)
}

/// One command, by its parts: no shell reads them on the way.
pub fn exec(key: &Id, one: &Id, command: &[String], cwd: &str, timeout_s: u64) -> RequestFrame {
    let path = format!("{}/exec", sandbox_path(key));
    let name = label::key_label(one);
    let body = json!({ "exec": name, "command": command, "cwd": cwd, "timeout_s": timeout_s });
    let asked_by = format!("{path}/{name}");
    change("POST", path, asked_by, Some(body))
}

/// The state of a command and a stretch of its output.
pub fn exec_read(key: &Id, one: &Id, from: u64, len: u64) -> RequestFrame {
    let path = format!("{}/exec/{}", sandbox_path(key), label::key_label(one));
    let (from, len) = (from.to_string(), len.to_string());
    RequestFrame {
        query: vec![("from".into(), from), ("len".into(), len)],
        ..request("GET", path)
    }
}

// ---- The answers. Each reads whole or is none: a missing or a wrong field is never taken for nothing. ----

fn body(far: &FarAnswer) -> Option<Value> {
    (200..300).contains(&far.status).then_some(())?;
    serde_json::from_slice(&far.body).ok()
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

fn number(value: &Value, field: &str) -> Option<u64> {
    value.get(field)?.as_u64()
}

fn at(value: &Value, field: &str) -> Option<Moment> {
    moment::read(text(value, field)?)
}

/// A field that may say `null`, or stay away, and is read whole when it says something.
fn maybe<T>(value: &Value, field: &str, read: fn(&Value, &str) -> Option<T>) -> Option<Option<T>> {
    match value.get(field) {
        None | Some(Value::Null) => Some(None),
        Some(_) => read(value, field).map(Some),
    }
}

/// A list by name that reads whole.
fn map<T: serde::de::DeserializeOwned>(value: &Value, field: &str) -> Option<BTreeMap<String, T>> {
    serde_json::from_value(value.get(field)?.clone()).ok()
}

/// An amount is a decimal text. It is read by its digits, in millionths of a dollar, and rounded up.
fn dollars(value: &Value, field: &str) -> Option<u64> {
    money::decimal_up(text(value, field)?, 6)
}

fn flag(value: &Value, field: &str) -> Option<bool> {
    value.get(field)?.as_bool()
}

fn each<T>(value: &Value, field: &str, read: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value.get(field)?.as_array()?.iter().map(read).collect()
}

/// A label of a thing, empty when it has none.
fn tag(value: &Value, name: &str) -> String {
    let tags = value.get("tags").and_then(|tags| text(tags, name));
    tags.unwrap_or_default().to_owned()
}

/// The digest of the control app this pack carries, as the app answers it.
pub fn control_app() -> String {
    let hash = ContentHash::of(crate::declaration::CONTROL_APP);
    format!("blake3:{}", hex::encode(&hash.0))
}

/// In whose workspace a control app answers, and whether it is the very one this pack carries.
pub fn version_seen(far: &FarAnswer) -> Option<(String, bool)> {
    let value = body(far)?;
    let same = text(&value, "digest")? == control_app() && number(&value, "api_version")? == 1;
    Some((text(&value, "workspace")?.into(), same))
}

pub fn tariff_seen(far: &FarAnswer) -> Option<Tariff> {
    let value = body(far)?;
    let gpus = value.get("gpu_per_hour_usd")?;
    let gpu = |(name, _): &(&str, u64)| match gpus.get(*name) {
        None => Some(None),
        Some(_) => dollars(gpus, name).map(|price| Some((String::from(*name), price))),
    };
    let gpus: Option<Vec<_>> = GPUS.iter().map(gpu).collect();
    let quantum_s = number(&value, "quantum_s").filter(|s| *s > 0)?;
    Some(Tariff {
        id: text(&value, "tariff").filter(|id| !id.is_empty())?.into(),
        rounding_ms: quantum_s.checked_mul(1_000)?,
        vcpu_hour: dollars(&value, "cpu_per_vcpu_hour_usd")?,
        gib_hour: dollars(&value, "ram_per_gib_hour_usd")?,
        gpu_hour: gpus?.into_iter().flatten().collect(),
        control_hour: dollars(&value, "control_app_per_container_hour_usd")?,
        control_call_s: number(&value, "control_app_bound_s_per_call")?,
    })
    .filter(|_| text(&value, "currency") == Some("USD"))
}

/// A sandbox as the control app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxSeen {
    pub seen: BoxObs,
    /// It ended, and when, by Modal's word.
    pub over: bool,
    pub ended: Option<Moment>,
    /// The volumes made with it, by name: the id Modal gave each.
    pub volumes: BTreeMap<String, String>,
}

impl BoxSeen {
    /// Whether every volume that was held for it stands under an id of its own.
    pub fn confirms(&self, reserved: &Reserved) -> bool {
        let confirmed = |(name, _): &(String, u64)| self.volumes.contains_key(name);
        reserved.iter().all(confirmed)
    }
}

/// Modal gives no id of a sandbox twice, so the id is the incarnation too.
fn a_box(value: &Value) -> Option<BoxSeen> {
    let (id, state) = (text(value, "id")?, text(value, "state")?);
    let seen = BoxObs {
        id: id.into(),
        incarnation: id.into(),
        vault_tag: tag(value, label::VAULT),
        lease_tag: tag(value, label::LEASE),
        class: String::new(),
        region: String::new(),
        phase: match state {
            "created" | "scheduled" | "starting" => BoxPhase::Starting,
            "ready" | "running" => BoxPhase::Running,
            "terminating" | "terminated" => BoxPhase::Deleting,
            _ => BoxPhase::Unknown,
        },
        created_at: maybe(value, "created_at", at)?,
        last_activity: maybe(value, "last_exec_at", at)?,
    };
    Some(BoxSeen {
        seen,
        over: state == "terminated",
        ended: maybe(value, "ended_at", at)?,
        volumes: maybe(value, "volumes", map)?.unwrap_or_default(),
    })
}

/// What the control app says of the create of a key.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    Box(BoxSeen),
    /// It was refused for good and nothing was made, for this reason.
    Refused(String),
    /// It was asked for, and nobody knows of a sandbox.
    Asked,
}

pub fn made(far: &FarAnswer) -> Option<Made> {
    let value = body(far)?;
    Some(match text(&value, "state")? {
        "refused" => Made::Refused(text(&value, "reason")?.into()),
        "asked" => Made::Asked,
        _ => Made::Box(a_box(&value)?),
    })
}

/// A volume by the id Modal gave it: another one of its name has another id. Its bytes are the most it may have. Modal
/// holds a volume to nothing; the control app ends the box of a scratch volume at the bytes it was made for.
fn a_volume(value: &Value) -> Option<VolumeObs> {
    let (size, most) = (
        maybe(value, "size_bytes", number)?,
        number(value, "max_bytes")?,
    );
    let scratch = flag(value, "scratch")?;
    Some(VolumeObs {
        id: text(value, "name")?.into(),
        incarnation: text(value, "incarnation")?.into(),
        vault_tag: tag(value, label::VAULT),
        lease_tag: tag(value, label::LEASE),
        bytes: size.unwrap_or(0).max(most),
        bytes_max: scratch.then_some(most),
        mounted: maybe(value, "mounted", flag)?,
        scratch,
        created_at: maybe(value, "created_at", at)?,
        last_used_at: maybe(value, "last_used_at", at)?,
    })
}

/// What one lease cost, as far as the report goes. It is final when its box ended and Modal says that its charge is.
/// Every box costs something: nothing at all means that the report does not name the lease.
fn a_charge(value: &Value, report_end: Moment) -> Option<PostingObs> {
    let (lease, amount) = (text(value, label::LEASE)?, dollars(value, "cost_usd")?);
    let (ended, last) = (maybe(value, "ended_at", at)?, flag(value, "final")?);
    Some(PostingObs {
        id: format!("lease/{lease}"),
        lease_tag: lease.into(),
        unit: usd_micro(),
        amount,
        at: ended.unwrap_or(report_end).min(report_end),
        settled: last && amount > 0 && ended.is_some(),
    })
}

/// Every amount is in millionths of a dollar.
pub fn usd_micro() -> BillUnit {
    BillUnit {
        class: BillUnitClass::Credit,
        name: unit::USD_MICRO,
    }
}

/// One reading of a workspace: its money, its boxes and its volumes. Amounts are in millionths of a dollar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meter {
    pub workspace: String,
    pub as_of: Moment,
    pub cycle_start: Moment,
    pub cycle_end: Moment,
    pub metered: u64,
    pub credits_applied: u64,
    /// What reached a card. It is never worked out from the two others.
    pub billed: u64,
    /// Where the report was cut off. That is no word on what may still change before it.
    pub report_end: Moment,
    /// The moment up to which Modal says that nothing changes any more; `None`: it says so of none.
    pub through: Option<Moment>,
    pub spent: Vec<PostingObs>,
    pub boxes: Vec<BoxObs>,
    pub volumes: Vec<VolumeObs>,
    /// The bytes the control app holds for volumes that it did not confirm, by name.
    pub pending: BTreeMap<String, u64>,
    /// Nothing is missing, the size of no volume either.
    pub whole: bool,
    pub tariff: String,
}

impl Meter {
    pub fn lists(&self, name: &str) -> bool {
        self.volumes.iter().any(|one| one.id == name)
    }
}

/// A reading whose moments do not follow on each other is none.
pub fn meter_seen(far: &FarAnswer) -> Option<Meter> {
    let value = body(far)?;
    let (billing, cycle) = (value.get("billing")?, value.get("cycle")?);
    let report_end = at(billing, "report_end")?;
    let sized = |one: &Value| Some(one.get("size_bytes")?.is_u64());
    let sized = each(&value, "volumes", sized)?
        .into_iter()
        .all(|sized| sized);
    let meter = Meter {
        workspace: text(&value, "workspace")?.into(),
        as_of: at(&value, "as_of")?,
        cycle_start: at(cycle, "start")?,
        cycle_end: at(cycle, "end")?,
        metered: dollars(billing, "metered_usd")?,
        credits_applied: dollars(billing, "credits_applied_usd")?,
        billed: dollars(billing, "billed_usd")?,
        report_end,
        through: maybe(billing, "through", at)?,
        spent: each(&value, "by_lease", |one| a_charge(one, report_end))?,
        boxes: each(&value, "sandboxes", |one| Some(a_box(one)?.seen))?,
        volumes: each(&value, "volumes", a_volume)?,
        pending: map(&value, "pending_bytes")?,
        whole: flag(&value, "whole")? && sized,
        tariff: text(&value, "tariff")?.into(),
    };
    let (from, to) = (meter.cycle_start, meter.cycle_end);
    let in_order = [from, report_end, meter.as_of, to].is_sorted();
    let in_report = meter.through.is_none_or(|one| one <= report_end);
    (in_report && in_order).then_some(meter)
}

pub fn exec_seen(far: &FarAnswer, exec_id: Id, from: u64) -> Option<ExecSeen> {
    let value = body(far)?;
    let timed_out = value.get("timed_out").and_then(Value::as_bool) == Some(true);
    let state = match text(&value, "state")? {
        "running" => ExecState::Running,
        "ended" if timed_out => ExecState::TimedOut,
        "ended" => ExecState::Exited,
        _ => ExecState::CannotTell,
    };
    let exit = maybe(&value, "exit_code", |value, field| {
        i32::try_from(value.get(field)?.as_i64()?).ok()
    })?;
    // An end without its code is no end that was read.
    if state == ExecState::Exited && exit.is_none() {
        return None;
    }
    let out = hex::decode_vec(text(&value, "out").unwrap_or_default())?;
    Some(ExecSeen {
        v: V1,
        exec_id,
        state,
        exit,
        took_ms: maybe(&value, "took_ms", number)?,
        from,
        out_len: maybe(&value, "out_len", number)?.unwrap_or(0),
        out,
    })
}

/// The digest an answer is kept by.
pub fn evidence(bytes: &[u8]) -> Id {
    Id::of(crate::purposes::EVIDENCE, &[bytes])
}
