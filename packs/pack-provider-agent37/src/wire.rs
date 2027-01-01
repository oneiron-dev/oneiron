//! The requests to Agent37 and the reading of its answers, as pure functions.
//!
//! Two hosts, each with a key of its own: `api.agent37.com` takes it as a bearer token, `sandbox.agent37.app` in the header
//! `X-Agent37-Key`. Where a key goes is the broker's to place; a request here names no login and carries no such header. The
//! host writes `Idempotency-Key` itself and lets no request that names it leave, so a create is known by its name.

use crate::price::{Class, Size};
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::Switch;
use forms_compute::kit::{label, moment, money};
use forms_compute::rent::{BoxObs, BoxPhase};
use serde_json::{Value, json};

pub const API: &str = "api.agent37.com";
pub const SANDBOX: &str = "sandbox.agent37.app";
/// The one region whose name is known.
pub const REGION: &str = "us";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
#[rustfmt::skip]
pub fn requests() -> RequestTable {
    use RequestClass::{Destructive, Pay, Read, Write};
    let shapes = [
        (API, "GET", "/v1/billing", Read),
        (API, "GET", "/v1/usage", Read),
        (API, "GET", "/v1/instances", Read),
        (API, "GET", "/v1/instances/*", Read),
        (API, "POST", "/v1/instances", Pay),
        (API, "DELETE", "/v1/instances/*", Destructive),
        (SANDBOX, "POST", "/v1/instances/*/exec", Write),
    ];
    let shape = |(host, method, path, class): (&str, &str, &str, _)| RequestShape {
        host: host.into(), method: method.into(), path: path.into(), class,
    };
    RequestTable { shapes: shapes.into_iter().map(shape).collect() }
}

/// An id of an instance, safe as one segment of a path.
pub fn plain(id: &str) -> bool {
    let fits = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (1..=128).contains(&id.len()) && id.bytes().all(fits)
}

// ---- The requests. None names a login: the body adds the handle. ----

fn request(host: &str, method: &str, path: String) -> RequestFrame {
    RequestFrame {
        host: host.into(),
        method: method.into(),
        path,
        ..RequestFrame::default()
    }
}

fn with_body(mut frame: RequestFrame, body: &Value) -> RequestFrame {
    frame.headers = vec![("Content-Type".into(), "application/json".into())];
    frame.body = body.to_string().into_bytes();
    frame
}

pub fn billing() -> RequestFrame {
    request(API, "GET", "/v1/billing".into())
}

pub fn usage() -> RequestFrame {
    request(API, "GET", "/v1/usage".into())
}

pub fn instances() -> RequestFrame {
    request(API, "GET", "/v1/instances".into())
}

pub fn instance(id: &str) -> RequestFrame {
    request(API, "GET", format!("/v1/instances/{id}"))
}

/// What an instance is made with.
pub struct Create<'a> {
    /// The label of the create's key: no other create gives it.
    pub name: &'a str,
    pub vault_tag: &'a str,
    pub class: Class,
    pub size: Size,
    /// The template it starts from; empty: Agent37's own.
    pub template: &'a str,
    /// Asleep after so long with nothing done on it.
    pub idle_seconds: u64,
    /// Deleted after so long asleep or stopped.
    pub delete_seconds: u64,
}

pub fn create(ask: &Create) -> RequestFrame {
    let size = ask.size;
    let mut body = json!({
        "name": ask.name,
        "labels": { label::VAULT: ask.vault_tag, label::LEASE: ask.name },
        "type": ask.class.name(),
        "region": REGION,
        "resources": { "cpu": size.cpu, "memory": size.memory_gb, "disk": size.disk_gb },
        "auto_sleep": true,
        "idle_timeout_seconds": ask.idle_seconds,
        "auto_delete_seconds": ask.delete_seconds,
    });
    if !ask.template.is_empty() {
        body["template"] = json!(ask.template);
    }
    let mut frame = with_body(request(API, "POST", "/v1/instances".into()), &body);
    // No question names an instance by its name or its labels: the whole list is asked for, and says nothing of one create
    // to a reader that does not know which one it reads for. `look_up` knows, and looks through it again.
    frame.look_up = Some(seen_at("/v1/instances".into()));
    frame
}

pub fn delete(id: &str) -> RequestFrame {
    let path = format!("/v1/instances/{id}");
    RequestFrame {
        look_up: Some(seen_at(path.clone())),
        ..request(API, "DELETE", path)
    }
}

/// One command in an instance, at the second host. No entry of this pack sends it yet.
pub fn exec(id: &str, command: &str) -> RequestFrame {
    let body = json!({ "command": command, "background": false });
    let path = format!("/v1/instances/{id}/exec");
    with_body(request(SANDBOX, "POST", path), &body)
}

/// The question that tells what became of a change.
fn seen_at(path: String) -> LookUpFrame {
    LookUpFrame {
        method: "GET".into(),
        path,
        ..LookUpFrame::default()
    }
}

// ---- The answers. What does not read whole says nothing. ----

fn body(far: &FarAnswer) -> Option<Value> {
    (200..300).contains(&far.status).then_some(())?;
    let value: Value = serde_json::from_slice(&far.body).ok()?;
    value.is_object().then_some(value)
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

/// An amount as its shortest text, a number or a text at Agent37: nothing is worked out in floating point.
fn amount(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// The wallet of an account. A field that is missing or of another kind is not known, and what is not known never passes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Billing {
    /// In millionths of a US dollar, rounded down.
    pub balance: Option<u64>,
    /// The memory all its awake instances may have together.
    pub memory_limit_gb: Option<u64>,
    pub past_due: Option<bool>,
    pub auto_top_up: Switch,
}

pub fn billing_seen(far: &FarAnswer) -> Option<Billing> {
    let value = body(far)?;
    let down = |field, places| money::decimal_down(&amount(value.get(field))?, places);
    let top_up = value.pointer("/auto_top_up/enabled");
    Some(Billing {
        balance: down("balance_usd", 6),
        memory_limit_gb: down("memory_limit_gb", 0),
        past_due: value.get("past_due").and_then(Value::as_bool),
        auto_top_up: match top_up.and_then(Value::as_bool) {
            Some(true) => Switch::On,
            Some(false) => Switch::Off,
            None => Switch::Unknown,
        },
    })
}

/// An instance as Agent37 shows it. Its id is its incarnation too: no second instance gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub seen: BoxObs,
    pub name: String,
    pub memory_gb: Option<u64>,
}

impl Instance {
    /// It goes by the label of this create's key, whoever made it.
    pub fn claims(&self, name: &str) -> bool {
        self.name == name || self.seen.lease_tag == name
    }

    /// Made by this create of this vault: both its labels say so. One that shows no label at all is known by its id, when
    /// the create itself was answered with that one; anybody may give a name.
    pub fn is_of(&self, tag: &str, name: &str, made: Option<&str>) -> bool {
        let labels = (self.seen.vault_tag.as_str(), self.seen.lease_tag.as_str());
        let known = labels == ("", "") && made == Some(self.seen.id.as_str());
        self.name == name && (labels == (tag, name) || known)
    }

    /// Whether its memory counts: one of a state nobody knows is awake.
    pub fn awake(&self) -> bool {
        self.seen.phase != BoxPhase::Stopped
    }
}

fn one(value: &Value) -> Option<Instance> {
    let id = text(value, "id").filter(|id| plain(id))?;
    let label = |name: &str| text(value.get("labels")?, name);
    let seen = BoxObs {
        id: id.to_owned(),
        incarnation: id.to_owned(),
        vault_tag: label(label::VAULT).unwrap_or_default().to_owned(),
        lease_tag: label(label::LEASE).unwrap_or_default().to_owned(),
        class: text(value, "type").unwrap_or_default().to_owned(),
        region: text(value, "region").unwrap_or_default().to_owned(),
        phase: match text(value, "status")? {
            "starting" => BoxPhase::Starting,
            "running" => BoxPhase::Running,
            "asleep" | "sleeping" | "stopped" => BoxPhase::Stopped,
            "deleting" => BoxPhase::Deleting,
            _ => BoxPhase::Unknown,
        },
        created_at: text(value, "created_at").and_then(moment::read),
        last_activity: None,
    };
    let memory = amount(value.pointer("/resources/memory"));
    Some(Instance {
        seen,
        name: text(value, "name").unwrap_or_default().to_owned(),
        memory_gb: memory.and_then(|memory| money::decimal_up(&memory, 0)),
    })
}

pub fn instance_seen(far: &FarAnswer) -> Option<Instance> {
    one(&body(far)?)
}

/// The instances of the account. Not whole: Agent37 says that more follow, and no way to ask for them is known.
pub struct Listing {
    pub items: Vec<Instance>,
    pub whole: bool,
}

impl Listing {
    /// The memory of everything awake; nothing when it is not known of each.
    pub fn awake_gb(&self) -> Option<u64> {
        let awake = self.items.iter().filter(|one| one.awake());
        let memory: Option<Vec<u64>> = awake.map(|one| one.memory_gb).collect();
        money::sum(memory.filter(|_| self.whole)?)
    }
}

pub fn instances_seen(far: &FarAnswer) -> Option<Listing> {
    let value = body(far)?;
    let items = value.get("data")?.as_array()?;
    let said = |field: &str| value.get(field).unwrap_or(&Value::Null);
    let no_more = [&Value::Null, &Value::Bool(false)];
    let more = ["has_more", "next_cursor", "next_page"].map(said);
    Some(Listing {
        items: items.iter().map(one).collect::<Option<_>>()?,
        whole: more.iter().all(|more| no_more.contains(more)),
    })
}

/// The id of the instance a create was answered with: one of its own name, which shows both its labels or none.
pub fn made(far: &FarAnswer, tag: &str, name: &str) -> Option<String> {
    let one = instance_seen(far)?;
    let its_own = one.is_of(tag, name, Some(&one.seen.id));
    its_own.then_some(one.seen.id)
}
