//! The requests to the control app in a Modal workspace and the reading of its answers, as pure functions.

use crate::price::{GPUS, Size, Tariff};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ContentHash, FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::{label, moment, money};
use forms_compute::rent::{BoxPhase, ExecSeen, ExecState};
use forms_compute::{V1, VolumeMount};
use serde_json::{Value, json};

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
fn request(method: &str, path: String) -> RequestFrame {
    RequestFrame {
        method: method.into(),
        path,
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

pub fn version() -> RequestFrame {
    request("GET", "/v1/version".into())
}

pub fn tariff() -> RequestFrame {
    request("GET", "/v1/tariff".into())
}

pub fn meter(since: Moment) -> Option<RequestFrame> {
    Some(RequestFrame {
        query: vec![("since".into(), moment::write(since)?)],
        ..request("GET", "/v1/meter".into())
    })
}

fn sandbox_path(key: &Id) -> String {
    format!("/v1/sandboxes/{}", label::key_label(key))
}

/// What became of the create of a key.
pub fn sandbox(key: &Id) -> RequestFrame {
    request("GET", sandbox_path(key))
}

/// What a create says. Each field is checked before one is made.
pub struct Create<'a> {
    pub key: &'a Id,
    pub tag: &'a str,
    pub image: &'a str,
    pub size: &'a Size,
    pub timeout_s: u64,
    pub idle_s: u64,
    pub volumes: &'a [VolumeMount],
    pub offline: bool,
    /// The control app makes nothing after this moment.
    pub accept_by: Moment,
}

const SCRATCH: &str = "oneiron-scratch-";
/// A name at Modal has less than 64 characters.
const VOLUME_ID_CHARS: usize = 40;

/// The name of a scratch volume: it follows from its key, so that a volume is made once.
pub fn volume_name(volume: &Id) -> String {
    let mut name = label::key_label(volume);
    name.truncate(VOLUME_ID_CHARS);
    format!("{SCRATCH}{name}")
}

/// The paid create: a box that Modal ends at its time, with its labels and its volumes in the one call.
pub fn create(asked: &Create) -> Option<RequestFrame> {
    let volume = |one: &VolumeMount| {
        json!({ "name": volume_name(&one.volume), "path": one.target, "create": true,
            "growth_mib": one.write_growth_mib })
    };
    let body = json!({
        "key": label::key_label(asked.key),
        "vault": asked.tag,
        "image": asked.image,
        "cpu": asked.size.vcpus,
        "memory_mib": asked.size.memory_mib,
        "gpu": asked.size.gpu,
        "timeout_s": asked.timeout_s,
        "idle_timeout_s": asked.idle_s,
        "accept_by": moment::write(asked.accept_by)?,
        "volumes": asked.volumes.iter().map(volume).collect::<Vec<_>>(),
        "block_network": asked.offline,
        "cidr_allowlist": null,
    });
    let asked_by = sandbox_path(asked.key);
    Some(change("POST", "/v1/sandboxes".into(), asked_by, Some(body)))
}

pub fn delete_sandbox(key: &Id) -> RequestFrame {
    change("DELETE", sandbox_path(key), sandbox_path(key), None)
}

/// The end of a volume. What tells of it is the meter, which lists every one.
pub fn delete_volume(name: &str, since: Moment) -> Option<RequestFrame> {
    Some(RequestFrame {
        look_up: Some(LookUpFrame {
            method: "GET".into(),
            path: "/v1/meter".into(),
            query: meter(since)?.query,
            ..LookUpFrame::default()
        }),
        ..request("DELETE", format!("/v1/volumes/{name}"))
    })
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
    RequestFrame {
        query: vec![
            ("from".into(), from.to_string()),
            ("len".into(), len.to_string()),
        ],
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

/// An amount is a decimal text. It is read by its digits, in millionths of a dollar, and rounded up.
fn dollars(value: &Value, field: &str) -> Option<u64> {
    money::decimal_up(text(value, field)?, 6)
}

fn each<T>(value: &Value, field: &str, read: fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value.get(field)?.as_array()?.iter().map(read).collect()
}

/// A label of a thing, empty when it has none.
fn tag(value: &Value, name: &str) -> String {
    let tags = value.get("tags").and_then(|tags| text(tags, name));
    tags.unwrap_or_default().to_owned()
}

/// The digest of the control app this pack carries, as the app answers it.
pub fn control_app() -> String {
    let hash = ContentHash::of(crate::declaration::CONTROL_APP).0;
    hash.iter().fold("blake3:".to_owned(), |text, byte| {
        text + &format!("{byte:02x}")
    })
}

/// Which control app answers, and in whose workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub digest: String,
    pub api: u64,
    pub workspace: String,
}

pub fn version_seen(far: &FarAnswer) -> Option<Version> {
    let value = body(far)?;
    Some(Version {
        digest: text(&value, "digest")?.into(),
        api: number(&value, "api_version")?,
        workspace: text(&value, "workspace")?.into(),
    })
}

pub fn tariff_seen(far: &FarAnswer) -> Option<Tariff> {
    let value = body(far)?;
    let gpus = value.get("gpu_per_hour_usd")?;
    let gpu = |(name, _): &(&str, u64)| match gpus.get(*name) {
        None => Some(None),
        Some(_) => dollars(gpus, name).map(|price| Some((String::from(*name), price))),
    };
    let gpus: Option<Vec<_>> = GPUS.iter().map(gpu).collect();
    Some(Tariff {
        id: text(&value, "tariff").filter(|id| !id.is_empty())?.into(),
        rounding_ms: number(&value, "quantum_s")
            .filter(|s| *s > 0)?
            .checked_mul(1_000)?,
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
    pub id: String,
    pub vault_tag: String,
    pub lease_tag: String,
    /// `None`: it ended.
    pub phase: Option<BoxPhase>,
    pub created: Option<Moment>,
    pub touched: Option<Moment>,
    pub ended: Option<Moment>,
}

fn a_box(value: &Value) -> Option<BoxSeen> {
    Some(BoxSeen {
        id: text(value, "id")?.into(),
        vault_tag: tag(value, label::VAULT),
        lease_tag: tag(value, label::LEASE),
        phase: match text(value, "state")? {
            "created" | "scheduled" | "starting" => Some(BoxPhase::Starting),
            "ready" | "running" => Some(BoxPhase::Running),
            "terminating" => Some(BoxPhase::Deleting),
            "terminated" => None,
            _ => Some(BoxPhase::Unknown),
        },
        created: maybe(value, "created_at", at)?,
        touched: maybe(value, "last_exec_at", at)?,
        ended: maybe(value, "ended_at", at)?,
    })
}

/// What the control app says of the create of a key.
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

/// What one lease cost until the meter's `through`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spent {
    pub lease_tag: String,
    /// In millionths of a dollar, rounded up.
    pub amount: u64,
    /// When its box ended, by Modal's word.
    pub ended: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeSeen {
    pub name: String,
    pub vault_tag: String,
    pub lease_tag: String,
    pub scratch: bool,
    pub mounted: Option<bool>,
    /// `None`: its files were not added up.
    pub size_mib: Option<u64>,
    /// The most it was asked to grow to.
    pub peak_mib: u64,
    pub created: Option<Moment>,
    pub used: Option<Moment>,
}

fn a_volume(value: &Value) -> Option<VolumeSeen> {
    Some(VolumeSeen {
        name: text(value, "name")?.into(),
        vault_tag: tag(value, label::VAULT),
        lease_tag: tag(value, label::LEASE),
        scratch: value.get("scratch")?.as_bool()?,
        mounted: maybe(value, "mounted", |value, field| value.get(field)?.as_bool())?,
        size_mib: maybe(value, "size_mib", number)?,
        peak_mib: maybe(value, "peak_mib", number)?.unwrap_or(0),
        created: maybe(value, "created_at", at)?,
        used: maybe(value, "last_used_at", at)?,
    })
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
    pub through: Moment,
    pub spent: Vec<Spent>,
    pub boxes: Vec<BoxSeen>,
    pub volumes: Vec<VolumeSeen>,
    pub whole: bool,
    pub tariff: String,
}

/// A reading whose moments do not follow on each other is none.
pub fn meter_seen(far: &FarAnswer) -> Option<Meter> {
    let value = body(far)?;
    let (billing, cycle) = (value.get("billing")?, value.get("cycle")?);
    let spent = |one: &Value| {
        Some(Spent {
            lease_tag: text(one, label::LEASE)?.into(),
            amount: dollars(one, "cost_usd")?,
            ended: maybe(one, "ended_at", at)?,
        })
    };
    let meter = Meter {
        workspace: text(&value, "workspace")?.into(),
        as_of: at(&value, "as_of")?,
        cycle_start: at(cycle, "start")?,
        cycle_end: at(cycle, "end")?,
        metered: dollars(billing, "metered_usd")?,
        credits_applied: dollars(billing, "credits_applied_usd")?,
        billed: dollars(billing, "billed_usd")?,
        through: at(billing, "through")?,
        spent: each(&value, "by_lease", spent)?,
        boxes: each(&value, "sandboxes", a_box)?,
        volumes: each(&value, "volumes", a_volume)?,
        whole: value.get("whole")?.as_bool()?,
        tariff: text(&value, "tariff")?.into(),
    };
    let moments = [
        meter.cycle_start,
        meter.through,
        meter.as_of,
        meter.cycle_end,
    ];
    moments.is_sorted().then_some(meter)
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
    let out = decoded(maybe(&value, "out", |value, field| {
        Some(text(value, field)?.to_owned())
    })?)?;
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

/// The bytes of a base64 text with its padding; `None` for what is none.
fn decoded(text: Option<String>) -> Option<Vec<u8>> {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let text = text.unwrap_or_default();
    text.len().is_multiple_of(4).then_some(())?;
    let digits = text.trim_end_matches('=');
    (text.len() - digits.len() <= 2).then_some(())?;
    let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0u32);
    for digit in digits.bytes() {
        let value = DIGITS.iter().position(|one| *one == digit)?;
        held = (held << 6 | value as u32) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

/// The digest an answer is kept by.
pub fn evidence(bytes: &[u8]) -> Id {
    Id::of(crate::purposes::EVIDENCE, &[bytes])
}
