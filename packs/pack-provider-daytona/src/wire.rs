//! The requests to Daytona and the reading of its answers, as pure functions.

use crate::price::Size;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::{label, moment, money};
use forms_compute::rent::BoxPhase;
use serde_json::{Value, json};

pub const API: &str = "app.daytona.io";
pub const PROXY: &str = "proxy.app.daytona.io";
pub const ANALYTICS: &str = "analytics.app.daytona.io";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(API, "GET", "/api/api-keys/current", RequestClass::Read),
        shape(API, "GET", "/api/organizations/*/usage", RequestClass::Read),
        shape(API, "GET", "/api/sandbox", RequestClass::Read),
        shape(API, "GET", "/api/sandbox/*", RequestClass::Read),
        shape(API, "POST", "/api/sandbox", RequestClass::Pay),
        shape(API, "POST", "/api/sandbox/*/stop", RequestClass::Write),
        shape(API, "DELETE", "/api/sandbox/*", RequestClass::Destructive),
        shape(
            ANALYTICS,
            "GET",
            "/organization/*/usage/sandbox",
            RequestClass::Read,
        ),
        shape(
            PROXY,
            "POST",
            "/toolbox/*/process/session",
            RequestClass::Write,
        ),
        shape(
            PROXY,
            "POST",
            "/toolbox/*/process/session/*/exec",
            RequestClass::Write,
        ),
        shape(
            PROXY,
            "GET",
            "/toolbox/*/process/session/*/command/*",
            RequestClass::Read,
        ),
        shape(
            PROXY,
            "GET",
            "/toolbox/*/process/session/*/command/*/logs",
            RequestClass::Read,
        ),
    ];
    RequestTable { shapes }
}

fn request(host: &str, method: &str, path: String) -> RequestFrame {
    RequestFrame {
        host: host.into(),
        method: method.into(),
        path,
        ..RequestFrame::default()
    }
}

/// A request that changes something, and the question that tells what became of it: the box itself, which Daytona
/// finds by its id and by its name. The header `Idempotency-Key` is the host's.
fn change(method: &str, path: String, one: &str) -> RequestFrame {
    RequestFrame {
        look_up: Some(LookUpFrame {
            method: "GET".into(),
            path: format!("/api/sandbox/{one}"),
            ..LookUpFrame::default()
        }),
        ..request(API, method, path)
    }
}

/// The key itself: whose it is, and what it may do.
pub fn key() -> RequestFrame {
    request(API, "GET", "/api/api-keys/current".into())
}

/// What the organization may use in each region, and uses now.
pub fn limits(organization: &str) -> RequestFrame {
    let path = format!("/api/organizations/{organization}/usage");
    request(API, "GET", path)
}

/// The most boxes one listing shows. As many as that may not be all of them.
const LISTED_MAX: usize = 200;

pub fn boxes() -> RequestFrame {
    RequestFrame {
        query: vec![("limit".into(), LISTED_MAX.to_string())],
        ..request(API, "GET", "/api/sandbox".into())
    }
}

/// One box, by its id or its name.
pub fn one_box(one: &str) -> RequestFrame {
    request(API, "GET", format!("/api/sandbox/{one}"))
}

/// What each box cost between two moments.
pub fn spent(organization: &str, from: Moment, to: Moment) -> Option<RequestFrame> {
    let path = format!("/organization/{organization}/usage/sandbox");
    Some(RequestFrame {
        query: vec![
            ("from".into(), moment::write(from)?),
            ("to".into(), moment::write(to)?),
        ],
        ..request(ANALYTICS, "GET", path)
    })
}

/// What a create says. Each field is checked before one is made.
pub struct Create<'a> {
    pub name: &'a str,
    pub tag: &'a str,
    /// The snapshot it starts from; empty: Daytona's own.
    pub snapshot: &'a str,
    pub region: &'a str,
    pub size: Size,
    pub stop_minutes: u64,
    pub offline: bool,
}

/// The paid create: a box that Daytona stops when it is idle, deletes at its stop and shows to nobody.
pub fn create(asked: &Create) -> RequestFrame {
    let mut body = json!({
        "name": asked.name,
        "target": asked.region,
        "public": false,
        "autoStopInterval": asked.stop_minutes,
        "autoDeleteInterval": 0,
        "networkBlockAll": asked.offline,
        "labels": { label::VAULT: asked.tag, label::LEASE: asked.name },
        "cpu": asked.size.cpu,
        "memory": asked.size.memory_gib,
        "disk": asked.size.disk_gib,
    });
    if !asked.snapshot.is_empty() {
        body["snapshot"] = asked.snapshot.into();
    }
    RequestFrame {
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: body.to_string().into_bytes(),
        ..change("POST", "/api/sandbox".into(), asked.name)
    }
}

pub fn stop(id: &str) -> RequestFrame {
    change("POST", format!("/api/sandbox/{id}/stop"), id)
}

pub fn delete(id: &str) -> RequestFrame {
    change("DELETE", format!("/api/sandbox/{id}"), id)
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

/// A time that may be absent, and is read whole when it is there.
fn maybe_at(value: &Value, field: &str) -> Option<Option<Moment>> {
    match value.get(field) {
        None | Some(Value::Null) => Some(None),
        Some(at) => moment::read(at.as_str()?).map(Some),
    }
}

/// Whose key it is, and what it may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub organization: String,
    permissions: Vec<String>,
}

impl Key {
    pub fn may(&self, what: &str) -> bool {
        self.permissions.iter().any(|one| one == what)
    }
}

pub fn key_seen(far: &FarAnswer) -> Option<Key> {
    let value = body(far)?;
    let permissions = value.get("permissions")?.as_array()?.iter();
    Some(Key {
        organization: text(&value, "organizationId")?,
        permissions: permissions
            .map(|one| one.as_str().map(str::to_owned))
            .collect::<Option<_>>()?,
    })
}

/// One thing an organization may use so much of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub used: u64,
    pub limit: u64,
    /// The most one box may have of it.
    pub one_box: u64,
}

impl Limit {
    pub fn free(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }
}

/// The limits of one class of boxes in one region: vCPUs, and GiB of memory and of disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionLimits {
    pub region: String,
    pub class: String,
    pub cpu: Limit,
    pub memory: Limit,
    pub disk: Limit,
}

pub fn limits_seen(far: &FarAnswer) -> Option<Vec<RegionLimits>> {
    let limit = |one: &Value, name: &str| {
        Some(Limit {
            used: number(one, &format!("current{name}Usage"))?,
            limit: number(one, &format!("total{name}Quota"))?,
            one_box: number(one, &format!("max{name}PerSandbox"))?,
        })
    };
    let region = |one: &Value| {
        Some(RegionLimits {
            region: text(one, "regionId")?,
            class: text(one, "sandboxClass")?,
            cpu: limit(one, "Cpu")?,
            memory: limit(one, "Memory")?,
            disk: limit(one, "Disk")?,
        })
    };
    let value = body(far)?;
    let regions = value.get("regionUsage")?.as_array()?;
    regions.iter().map(region).collect()
}

/// A box as Daytona shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxSeen {
    pub id: String,
    pub vault_tag: String,
    pub lease_tag: String,
    pub region: String,
    pub phase: BoxPhase,
    /// Its size, when it says one.
    pub size: Option<Size>,
    pub stop_minutes: Option<u64>,
    pub delete_minutes: Option<i64>,
    /// `None`: it does not say, or not as a boolean.
    pub public: Option<bool>,
    pub created: Option<Moment>,
    pub touched: Option<Moment>,
}

fn a_box(value: &Value) -> Option<BoxSeen> {
    let tag = |name: &str| {
        let labels = value.get("labels");
        labels
            .and_then(|labels| text(labels, name))
            .unwrap_or_default()
    };
    let size = || {
        Some(Size {
            cpu: u32::try_from(number(value, "cpu")?).ok()?,
            memory_gib: number(value, "memory")?,
            disk_gib: number(value, "disk")?,
        })
    };
    Some(BoxSeen {
        id: text(value, "id")?,
        vault_tag: tag(label::VAULT),
        lease_tag: tag(label::LEASE),
        region: text(value, "target").unwrap_or_default(),
        phase: match value.get("state")?.as_str()? {
            "creating" | "starting" | "restoring" | "pulling_snapshot" | "pending_build"
            | "building_snapshot" => BoxPhase::Starting,
            "started" => BoxPhase::Running,
            "stopping" | "stopped" | "archiving" | "archived" => BoxPhase::Stopped,
            "destroying" | "destroyed" => BoxPhase::Deleting,
            _ => BoxPhase::Unknown,
        },
        size: size(),
        stop_minutes: number(value, "autoStopInterval"),
        delete_minutes: value.get("autoDeleteInterval").and_then(Value::as_i64),
        public: value.get("public").and_then(Value::as_bool),
        created: maybe_at(value, "createdAt")?,
        touched: maybe_at(value, "lastActivityAt")?,
    })
}

pub fn box_seen(far: &FarAnswer) -> Option<BoxSeen> {
    a_box(&body(far)?)
}

/// The boxes of the organization, and whether they are surely all of them.
pub struct Boxes {
    pub whole: bool,
    pub boxes: Vec<BoxSeen>,
}

pub fn boxes_seen(far: &FarAnswer) -> Option<Boxes> {
    let value = body(far)?;
    let items = value.get("items")?.as_array()?;
    Some(Boxes {
        whole: items.len() < LISTED_MAX,
        boxes: items.iter().map(a_box).collect::<Option<_>>()?,
    })
}

/// What one box cost in the stretch asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spent {
    pub id: String,
    pub from: Moment,
    pub to: Moment,
    /// In millionths of a dollar, rounded up.
    pub amount: u64,
    /// Daytona itself says that nothing is added to it any more. No answer read so far says it.
    pub is_final: bool,
}

pub fn spent_seen(far: &FarAnswer) -> Option<Vec<Spent>> {
    let value = body(far)?;
    let one = |one: &Value| {
        Some(Spent {
            id: text(one, "sandboxId")?,
            from: moment::read(one.get("firstStart")?.as_str()?)?,
            to: moment::read(one.get("lastEnd")?.as_str()?)?,
            amount: price(one.get("totalPrice")?)?,
            is_final: one.get("final").and_then(Value::as_bool) == Some(true),
        })
    };
    value.as_array()?.iter().map(one).collect()
}

/// The places of a dollar an amount is kept to.
const PLACES: u32 = 6;

/// A price is a number. Its digits are read as they are written, and no sum is made of a fraction.
fn price(value: &Value) -> Option<u64> {
    let text = value.as_number()?.to_string();
    let Some((digits, places)) = text.split_once("e-") else {
        return money::decimal_up(&text, PLACES);
    };
    // A small one is written `5.4e-6`.
    let (units, part) = digits.split_once('.').unwrap_or((digits, ""));
    let places: usize = places.parse().ok()?;
    let zeros = places.checked_sub(units.len())?;
    money::decimal_up(&format!("0.{}{units}{part}", "0".repeat(zeros)), PLACES)
}

/// The digest an answer is kept by.
pub fn evidence(bytes: &[u8]) -> Id {
    Id::of(crate::purposes::EVIDENCE, &[bytes])
}
