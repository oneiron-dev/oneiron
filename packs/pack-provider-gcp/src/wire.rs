//! The requests to Google Cloud and the reading of its answers, as pure functions: the machines and disks of Compute
//! Engine (`compute/v1`), the billing of a project, and the cost messages of its budgets on Pub/Sub.
//!
//! A create names its own end: `maxRunDuration` with `instanceTerminationAction: DELETE`, and a disk that goes with the
//! machine. An insert, a stop and a delete answer an Operation, whose `targetId` is the machine's own number.

use crate::{price::Listed, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::{label, moment, money};
use forms_compute::names::unit;
use forms_compute::rent::{BoxObs, BoxPhase, ResourceRef, VolumeObs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const COMPUTE: &str = "compute.googleapis.com";
pub const BILLING: &str = "cloudbilling.googleapis.com";
pub const PUBSUB: &str = "pubsub.googleapis.com";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    use RequestClass::{Destructive, Pay, Read, Write};
    let shapes = [
        (
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/zones/*/instances/*",
            Read,
        ),
        (
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/zones/*/disks/*",
            Read,
        ),
        (
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/instances",
            Read,
        ),
        (
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/operations",
            Read,
        ),
        (
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/disks",
            Read,
        ),
        (
            COMPUTE,
            "POST",
            "/compute/v1/projects/*/zones/*/instances",
            Pay,
        ),
        (
            COMPUTE,
            "POST",
            "/compute/v1/projects/*/zones/*/instances/*/stop",
            Write,
        ),
        (
            COMPUTE,
            "DELETE",
            "/compute/v1/projects/*/zones/*/instances/*",
            Destructive,
        ),
        (
            COMPUTE,
            "DELETE",
            "/compute/v1/projects/*/zones/*/disks/*",
            Destructive,
        ),
        (BILLING, "GET", "/v1/projects/*/billingInfo", Read),
        (
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-budgets:pull",
            Write,
        ),
        (
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-budgets:acknowledge",
            Write,
        ),
    ];
    let shape = |(host, method, path, class): (&str, &str, &str, RequestClass)| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    RequestTable {
        shapes: shapes.map(shape).into(),
    }
}

/// The label of a disk that was made with one machine, to be thrown away with it. A lease's label alone says no such thing.
pub const SCRATCH: &str = "oneiron-scratch";

/// The two budgets of a billing account, by their names. Both tell their cost through the one subscription of the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Budget {
    /// The cost before any credit.
    Readout,
    /// The cost that no credit covers.
    Stop,
}

impl Budget {
    pub const ALL: [Budget; 2] = [Budget::Readout, Budget::Stop];

    pub fn name(self) -> &'static str {
        match self {
            Budget::Readout => "oneiron-readout",
            Budget::Stop => "oneiron-stop",
        }
    }
}

/// A name of a project, a zone or a machine type, safe as one segment of a path: lowercase letters, digits and `-`, a
/// letter first, no `-` last, at most 63.
pub fn plain(text: &str) -> bool {
    let fits = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    text.len() <= 63
        && text.bytes().all(fits)
        && text.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && !text.ends_with('-')
}

/// A thing in a zone as one id: neither part holds a dot.
pub fn place_id(zone: &str, name: &str) -> String {
    format!("{zone}.{name}")
}

pub fn read_place_id(id: &str) -> Option<(&str, &str)> {
    let parts = id.split_once('.');
    parts.filter(|(zone, name)| plain(zone) && plain(name))
}

/// The id Google keeps a request by (`requestId`, a UUID): the same one is the same request.
pub fn request_id(of: &Id) -> String {
    let hex = Id::of(purposes::REQUEST_ID, &[of.as_bytes()]).to_hex();
    let part = |from: usize, to: usize| &hex[from..to];
    let (a, b, c, d) = (part(0, 8), part(8, 12), part(12, 16), part(16, 20));
    format!("{a}-{b}-{c}-{d}-{}", part(20, 32))
}

// ---- The requests. None names a login: the body adds the handle. ----

fn request(host: &str, method: &str, path: String, query: &[(&str, &str)]) -> RequestFrame {
    let pair = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
    RequestFrame {
        host: host.into(),
        method: method.into(),
        path,
        query: query.iter().map(pair).collect(),
        ..RequestFrame::default()
    }
}

fn with_body(mut frame: RequestFrame, body: &Value) -> RequestFrame {
    frame.headers = vec![("Content-Type".into(), "application/json".into())];
    frame.body = body.to_string().into_bytes();
    frame
}

/// Everything of a sort in the project (`instances`, `disks` or `operations`), ours or not, that the filter lets
/// through: over every zone, a page at a time.
pub fn all(project: &str, what: &str, filter: &str, page: &str) -> RequestFrame {
    let path = format!("/compute/v1/projects/{project}/aggregated/{what}");
    let said = [("filter", filter), ("pageToken", page)];
    let said: Vec<_> = said.into_iter().filter(|(_, v)| !v.is_empty()).collect();
    request(COMPUTE, "GET", path, &said)
}

fn item(project: &str, zone: &str, what: &str, name: &str) -> String {
    format!("/compute/v1/projects/{project}/zones/{zone}/{what}/{name}")
}

/// One machine or one disk (`instances` or `disks`).
pub fn one(project: &str, zone: &str, what: &str, name: &str) -> RequestFrame {
    request(COMPUTE, "GET", item(project, zone, what, name), &[])
}

pub fn billing_info(project: &str) -> RequestFrame {
    let path = format!("/v1/projects/{project}/billingInfo");
    request(BILLING, "GET", path, &[])
}

/// What a machine is made with.
pub struct Create<'a> {
    pub project: &'a str,
    pub name: &'a str,
    pub vault_tag: &'a str,
    pub listed: &'a Listed,
    pub image: &'a str,
    /// Whole seconds, from its start to the moment Google deletes it.
    pub run_seconds: u64,
    pub create_key: &'a Id,
}

pub fn create(ask: &Create) -> RequestFrame {
    let (one, zone, project) = (ask.listed, &ask.listed.zone, ask.project);
    let labels = json!({ label::VAULT: ask.vault_tag, label::LEASE: ask.name });
    let mut disk_labels = labels.clone();
    disk_labels[SCRATCH] = json!("true");
    let body = json!({
        "name": ask.name,
        "machineType": format!("zones/{zone}/machineTypes/{}", one.machine_type()),
        "labels": labels,
        "disks": [{
            "boot": true,
            "autoDelete": true,
            "initializeParams": {
                "sourceImage": ask.image, "diskSizeGb": one.disk_gb.to_string(), "labels": disk_labels,
            },
        }],
        "networkInterfaces": [{
            "network": "global/networks/default",
            "accessConfigs": [{ "type": "ONE_TO_ONE_NAT", "name": "External NAT" }],
        }],
        "scheduling": {
            "provisioningModel": if one.spot() { "SPOT" } else { "STANDARD" },
            "maxRunDuration": { "seconds": ask.run_seconds.to_string() },
            "instanceTerminationAction": "DELETE",
            "onHostMaintenance": "TERMINATE",
            "automaticRestart": false,
        },
    });
    let path = format!("/compute/v1/projects/{project}/zones/{zone}/instances");
    let id = request_id(ask.create_key);
    let mut frame = with_body(request(COMPUTE, "POST", path, &[("requestId", &id)]), &body);
    // Google itself compares the key and the vault's tag, in the account's own project: the reader of the answer knows neither.
    let (vault, lease, tag, name) = (label::VAULT, label::LEASE, ask.vault_tag, ask.name);
    let ours =
        format!("(name = \"{name}\") (labels.{vault} = \"{tag}\") (labels.{lease} = \"{name}\")");
    frame.look_up = question(all(project, "instances", &ours, ""));
    frame
}

/// The question that tells what became of a change.
fn question(
    RequestFrame {
        method,
        path,
        query,
        ..
    }: RequestFrame,
) -> Option<LookUpFrame> {
    Some(LookUpFrame {
        method,
        path,
        query,
        ..LookUpFrame::default()
    })
}

/// The stop of a machine, or the delete of a machine or a disk.
pub fn end(project: &str, zone: &str, what: &str, name: &str, stop: bool, op: &Id) -> RequestFrame {
    let path = item(project, zone, what, name);
    let (method, asked) = match stop {
        true => ("POST", format!("{path}/stop")),
        false => ("DELETE", path),
    };
    RequestFrame {
        look_up: question(one(project, zone, what, name)),
        ..request(COMPUTE, method, asked, &[("requestId", &request_id(op))])
    }
}

fn subscription(project: &str, act: &str, body: &Value) -> RequestFrame {
    let path = format!("/v1/projects/{project}/subscriptions/oneiron-budgets:{act}");
    with_body(request(PUBSUB, "POST", path, &[]), body)
}

pub fn pull(project: &str) -> RequestFrame {
    subscription(project, "pull", &json!({ "maxMessages": 100 }))
}

pub fn acknowledge(project: &str, ids: &[String]) -> RequestFrame {
    subscription(project, "acknowledge", &json!({ "ackIds": ids }))
}

// ---- The answers. What does not read whole says nothing. ----

fn body(far: &FarAnswer) -> Option<Value> {
    (200..300).contains(&far.status).then_some(())?;
    serde_json::from_slice(&far.body).ok()
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

fn at(value: &Value, field: &str) -> Option<Moment> {
    moment::read(text(value, field)?)
}

/// The name a link ends in.
fn last<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    let end = text(value, field)?.rsplit('/').next();
    end.filter(|end| plain(end))
}

/// A number Google writes as a text.
fn digits(value: &Value, field: &str) -> Option<String> {
    let id = text(value, field)?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

fn label_of(value: &Value, name: &str) -> String {
    let labels = value.get("labels");
    let label = labels.and_then(|labels| text(labels, name));
    label.unwrap_or_default().to_owned()
}

/// One page of a listing over every zone. Not whole: a zone did not answer, so what is absent may stand there.
pub struct Listing<T> {
    pub items: Vec<T>,
    pub whole: bool,
    pub next: Option<String>,
}

impl<T> Listing<T> {
    /// Every zone answered, and no page follows.
    pub fn complete(&self) -> bool {
        self.whole && self.next.is_none()
    }
}

/// How one thing is read where it stands.
pub type Read<T> = fn(&Value) -> Option<T>;

/// The one thing an answer shows.
pub fn seen<T>(far: &FarAnswer, read: Read<T>) -> Option<T> {
    read(&body(far)?)
}

/// What a listing shows of this sort (`instances`, `disks` or `operations`).
pub fn listing<T>(far: &FarAnswer, what: &str, read: Read<T>) -> Option<Listing<T>> {
    let list = body(far)?;
    let empty = serde_json::Map::new();
    // A listing with nothing in it may leave `items` out, and then it says what it is.
    let zones = match list.get("items") {
        Some(zones) => zones.as_object()?,
        None => text(&list, "kind").map(|_| &empty)?,
    };
    let (mut items, mut whole) = (Vec::new(), true);
    for zone in zones.values() {
        let found = zone.get(what).and_then(Value::as_array);
        for one in found.into_iter().flatten() {
            items.push(read(one)?);
        }
        let warned = zone.pointer("/warning/code").and_then(Value::as_str);
        whole &= matches!(warned, None | Some("NO_RESULTS_ON_PAGE"));
    }
    let missed = list.get("unreachables").and_then(Value::as_array);
    whole &= missed.is_none_or(Vec::is_empty);
    let next = text(&list, "nextPageToken").filter(|next| !next.is_empty());
    let next = next.map(str::to_owned);
    Some(Listing { items, whole, next })
}

/// A machine as Google shows it. Its incarnation is its own number: no other machine has it, one made later under the
/// same name neither.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub seen: BoxObs,
    pub address: String,
    pub started: Option<Moment>,
    pub stopped: Option<Moment>,
}

pub fn machine(value: &Value) -> Option<Machine> {
    let address = value.pointer("/networkInterfaces/0/accessConfigs/0/natIP");
    let zone = last(value, "zone")?;
    let seen = BoxObs {
        id: place_id(zone, text(value, "name")?),
        incarnation: digits(value, "id")?,
        vault_tag: label_of(value, label::VAULT),
        lease_tag: label_of(value, label::LEASE),
        class: last(value, "machineType").unwrap_or_default().to_owned(),
        region: region_of(zone).to_owned(),
        phase: match text(value, "status")? {
            "PROVISIONING" | "STAGING" | "REPAIRING" => BoxPhase::Starting,
            "RUNNING" => BoxPhase::Running,
            "STOPPED" | "SUSPENDED" | "TERMINATED" => BoxPhase::Stopped,
            "STOPPING" | "SUSPENDING" | "PENDING_STOP" => BoxPhase::Deleting,
            _ => BoxPhase::Unknown,
        },
        created_at: at(value, "creationTimestamp"),
        last_activity: None,
    };
    Some(Machine {
        address: address.and_then(Value::as_str).unwrap_or("").to_owned(),
        started: at(value, "lastStartTimestamp").or(seen.created_at),
        stopped: at(value, "lastStopTimestamp"),
        seen,
    })
}

/// `us-central1` of `us-central1-a`.
pub fn region_of(zone: &str) -> &str {
    zone.rsplit_once('-').map_or(zone, |(region, _)| region)
}

pub fn disk(value: &Value) -> Option<VolumeObs> {
    const GIB: u64 = 1 << 30;
    let size: u64 = text(value, "sizeGb")?.parse().ok()?;
    let users = value.get("users").and_then(Value::as_array);
    let bytes = size.checked_mul(GIB)?;
    let seen = VolumeObs {
        id: place_id(last(value, "zone")?, text(value, "name")?),
        incarnation: digits(value, "id")?,
        vault_tag: label_of(value, label::VAULT),
        lease_tag: label_of(value, label::LEASE),
        bytes,
        bytes_max: Some(bytes),
        mounted: Some(users.is_some_and(|users| !users.is_empty())),
        scratch: label_of(value, SCRATCH) == "true",
        created_at: at(value, "creationTimestamp"),
        last_used_at: at(value, "lastDetachTimestamp").or_else(|| at(value, "lastAttachTimestamp")),
    };
    Some(seen)
}

/// Whether the machine or the disk an answer shows is the very one that is held: its place, its number and both its tags.
pub fn is_it(far: &FarAnswer, held: &ResourceRef) -> bool {
    let shown = |one: &Value| {
        let tags = [label::VAULT, label::LEASE].map(|tag| label_of(one, tag));
        Some((
            place_id(last(one, "zone")?, text(one, "name")?),
            digits(one, "id")?,
            tags,
        ))
    };
    let tags = [held.owner_tag.clone(), label::key_label(&held.create_key)];
    seen(far, shown) == Some((held.id.clone(), held.incarnation.clone(), tags))
}

/// Something Google did or does, for us or by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub kind: String,
    pub done: bool,
    /// It ended in an error, and changed nothing; its word says whether for the project's quota.
    pub failed: Option<Name>,
    pub target: Option<String>,
    /// What it is about, by its zone and name.
    pub about: Option<String>,
    pub began: Option<Moment>,
    pub ended: Option<Moment>,
}

pub fn operation(value: &Value) -> Option<Operation> {
    let errors = value.pointer("/error/errors").and_then(Value::as_array);
    let quota = |one: &Value| text(one, "code").is_some_and(|code| code.contains("QUOTA"));
    let failed = match errors {
        Some(errors) if errors.iter().any(quota) => Some(words::QUOTA),
        _ => value.get("error").map(|_| words::PROVIDER_REFUSED),
    };
    let about = || {
        let mut parts = text(value, "targetLink")?.rsplit('/');
        let (name, _, zone) = (parts.next()?, parts.next()?, parts.next()?);
        (plain(name) && plain(zone)).then(|| place_id(zone, name))
    };
    let operation = Operation {
        kind: text(value, "operationType").unwrap_or_default().to_owned(),
        done: text(value, "status")? == "DONE",
        failed,
        target: digits(value, "targetId"),
        about: about(),
        began: at(value, "insertTime"),
        ended: at(value, "endTime"),
    };
    Some(operation)
}

/// What a create that Google took answers: why it failed, or the id and the number of the machine of this name and tag.
/// It is the operation that makes the machine, or the listing in which a question about the create finds it.
pub fn made(far: &FarAnswer, name: &str, tag: &str) -> (Option<Name>, Option<(String, String)>) {
    let value = body(far).unwrap_or_default();
    let called = |id: &String| read_place_id(id).is_some_and(|(_, called)| called == name);
    if let Some(op) = operation(&value) {
        return (op.failed, op.about.filter(called).zip(op.target));
    }
    let one = the_one(far).filter(|one| one.vault_tag == tag && one.lease_tag == name);
    (None, one.map(|one| (one.id, one.incarnation)))
}

/// The one machine a whole listing shows, under the name its own label says.
pub fn the_one(far: &FarAnswer) -> Option<BoxObs> {
    let listed = listing(far, "instances", machine).filter(Listing::complete)?;
    let [one] = <[Machine; 1]>::try_from(listed.items).ok()?;
    let named = read_place_id(&one.seen.id).is_some_and(|(_, name)| name == one.seen.lease_tag);
    (named && !one.seen.vault_tag.is_empty()).then_some(one.seen)
}

/// The billing account this project is on, and whether billing is on.
pub fn billing_seen(far: &FarAnswer, project: &str) -> Option<(String, bool)> {
    let value = body(far)?;
    (text(&value, "name")? == format!("projects/{project}/billingInfo")).then_some(())?;
    let account = text(&value, "billingAccountName").unwrap_or_default();
    // Google leaves a field out that is empty or false.
    let on = value.get("billingEnabled").is_some_and(|on| on == true);
    Some((account.to_owned(), on))
}

/// One cost message, whole. Each is a reading of its budget's whole month: two are never added up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub budget: Budget,
    /// The unit of credit its currency is counted in.
    pub unit: Name,
    pub cost: u64,
    /// The amount the Owner gave the budget, rounded down. It is a bound for a month, and no credit anybody granted.
    pub amount: u64,
    pub published: Moment,
}

/// A message that was pulled.
pub struct Message {
    pub ack_id: String,
    /// The billing account it is about, when it says one.
    pub billing_account: Option<String>,
    pub published: Option<Moment>,
    /// `None`: it does not read, and a cost may stand in it. `Some(None)`: it is another budget's.
    pub cost: Option<Option<Cost>>,
}

pub fn pulled(far: &FarAnswer) -> Option<Vec<Message>> {
    let value = body(far)?;
    let messages = match value.get("receivedMessages") {
        Some(messages) => messages.as_array()?.as_slice(),
        None => &[],
    };
    let read = |one: &Value| {
        let message = one.get("message").unwrap_or(&Value::Null);
        let account = message.pointer("/attributes/billingAccountId");
        let account = account.and_then(Value::as_str);
        Some(Message {
            ack_id: text(one, "ackId")?.to_owned(),
            billing_account: account.map(|number| format!("billingAccounts/{number}")),
            published: at(message, "publishTime"),
            cost: cost(message),
        })
    };
    messages.iter().map(read).collect()
}

fn cost(message: &Value) -> Option<Option<Cost>> {
    let said: Value = serde_json::from_slice(&base64(text(message, "data")?)?).ok()?;
    let name = text(&said, "budgetDisplayName")?;
    let Some(budget) = Budget::ALL.into_iter().find(|one| one.name() == name) else {
        return Some(None);
    };
    // The shortest text that is this number, read by its digits: nothing is worked out in floating point.
    let amount = |field: &str| plain_decimal(&said.get(field)?.as_number()?.to_string());
    Some(Some(Cost {
        budget,
        unit: match text(&said, "currencyCode")? {
            "USD" => unit::USD_MICRO,
            "JPY" => unit::JPY_MICRO,
            _ => return None,
        },
        cost: money::decimal_up(&amount("costAmount")?, 6)?,
        amount: money::decimal_down(&amount("budgetAmount")?, 6)?,
        published: at(message, "publishTime")?,
    }))
}

/// A decimal written with an exponent (`1.5e-7`), without it: the point moves, and no digit is lost.
fn plain_decimal(text: &str) -> Option<String> {
    let (digits, by) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let by: i32 = by.parse().ok().filter(|by| (-400..=400).contains(by))?;
    let zeros = "0".repeat(by.unsigned_abs() as usize);
    let (whole, part) = (format!("{zeros}{whole}"), format!("{part}{zeros}"));
    let all = format!("{whole}{part}");
    let point = whole.len().checked_add_signed(by as isize)?;
    Some(format!("{}.{}", all.get(..point)?, all.get(point..)?))
}

/// Standard base 64, padded or not.
fn base64(text: &str) -> Option<Vec<u8>> {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut held, mut bits) = (Vec::new(), 0, 0);
    for byte in text.trim_end_matches('=').bytes() {
        held = (held << 6) | DIGITS.iter().position(|digit| *digit == byte)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}
