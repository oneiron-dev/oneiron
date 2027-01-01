//! The requests to Google Cloud and the reading of its answers, as pure functions: the machines and disks of Compute
//! Engine (`compute/v1`), the billing of a project, and the cost messages of its budgets on Pub/Sub.
//!
//! A create names its own end: `maxRunDuration` with `instanceTerminationAction: DELETE`, and a disk that goes with the
//! machine. An insert, a stop and a delete answer an Operation, whose `targetId` is the machine's own number.

use crate::{price::Listed, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use forms_compute::kit::{label, moment, money};
use forms_compute::names::unit;
use forms_compute::rent::{BoxObs, BoxPhase, ResourceKind, ResourceRef, VolumeObs};
use serde_json::{Value, json};

pub const COMPUTE: &str = "compute.googleapis.com";
pub const BILLING: &str = "cloudbilling.googleapis.com";
pub const PUBSUB: &str = "pubsub.googleapis.com";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/zones/*/instances/*",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/instances",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/operations",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/disks",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/zones/*/disks/*",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "POST",
            "/compute/v1/projects/*/zones/*/instances",
            RequestClass::Pay,
        ),
        shape(
            COMPUTE,
            "POST",
            "/compute/v1/projects/*/zones/*/instances/*/stop",
            RequestClass::Write,
        ),
        shape(
            COMPUTE,
            "DELETE",
            "/compute/v1/projects/*/zones/*/instances/*",
            RequestClass::Destructive,
        ),
        shape(
            COMPUTE,
            "DELETE",
            "/compute/v1/projects/*/zones/*/disks/*",
            RequestClass::Destructive,
        ),
        shape(
            BILLING,
            "GET",
            "/v1/projects/*/billingInfo",
            RequestClass::Read,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-readout:pull",
            RequestClass::Write,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-readout:acknowledge",
            RequestClass::Write,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-stop:pull",
            RequestClass::Write,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-stop:acknowledge",
            RequestClass::Write,
        ),
    ];
    RequestTable { shapes }
}

/// The metadata key the pairing link rides under.
pub const PAIRING_LINK: &str = "oneiron-pairing-link";

/// The two budgets of a billing account, by their names, and the subscription each tells its cost through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    id.split_once('.')
        .filter(|(zone, name)| plain(zone) && plain(name))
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

fn aggregated(project: &str, what: &str, filter: &str, page: &str) -> RequestFrame {
    let path = format!("/compute/v1/projects/{project}/aggregated/{what}");
    let said = [("filter", filter), ("pageToken", page)];
    let said: Vec<_> = said.into_iter().filter(|(_, v)| !v.is_empty()).collect();
    request(COMPUTE, "GET", path, &said)
}

fn item(project: &str, zone: &str, what: &str, name: &str) -> String {
    format!("/compute/v1/projects/{project}/zones/{zone}/{what}/{name}")
}

/// Every machine of the project, ours or not, a page at a time.
pub fn instances(project: &str, page: &str) -> RequestFrame {
    aggregated(project, "instances", "", page)
}

/// Every disk of the project, a page at a time.
pub fn disks(project: &str, page: &str) -> RequestFrame {
    aggregated(project, "disks", "", page)
}

/// The machine of one name, in whatever zone.
pub fn find(project: &str, name: &str) -> RequestFrame {
    aggregated(project, "instances", &format!("name = \"{name}\""), "")
}

/// What became of a request of ours, by its `requestId`.
pub fn operation_of(project: &str, request_id: &str) -> RequestFrame {
    let filter = format!("clientOperationId = \"{request_id}\"");
    aggregated(project, "operations", &filter, "")
}

/// Everything that was done to one machine, by its number: also what Google did by itself.
pub fn operations_on(project: &str, target: &str) -> RequestFrame {
    aggregated(project, "operations", &format!("targetId = {target}"), "")
}

pub fn instance(project: &str, zone: &str, name: &str) -> RequestFrame {
    request(COMPUTE, "GET", item(project, zone, "instances", name), &[])
}

pub fn disk(project: &str, zone: &str, name: &str) -> RequestFrame {
    request(COMPUTE, "GET", item(project, zone, "disks", name), &[])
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
    pub link: &'a str,
    pub create_key: &'a Id,
}

pub fn create(ask: &Create) -> RequestFrame {
    let (one, zone) = (ask.listed, &ask.listed.zone);
    let labels = json!({ label::VAULT: ask.vault_tag, label::LEASE: ask.name });
    let mut body = json!({
        "name": ask.name,
        "machineType": format!("zones/{zone}/machineTypes/{}", one.machine_type()),
        "labels": labels,
        "disks": [{
            "boot": true,
            "autoDelete": true,
            "initializeParams": {
                "sourceImage": ask.image, "diskSizeGb": one.disk_gb.to_string(), "labels": labels,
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
    if !ask.link.is_empty() {
        body["metadata"] = json!({ "items": [{ "key": PAIRING_LINK, "value": ask.link }] });
    }
    // A machine type that brings its own devices names none here.
    if !one.accelerator.is_empty() {
        let kind = format!("zones/{zone}/acceleratorTypes/{}", one.accelerator);
        body["guestAccelerators"] =
            json!([{ "acceleratorType": kind, "acceleratorCount": one.devices }]);
    }
    let path = format!(
        "/compute/v1/projects/{}/zones/{zone}/instances",
        ask.project
    );
    let id = request_id(ask.create_key);
    let mut frame = with_body(request(COMPUTE, "POST", path, &[("requestId", &id)]), &body);
    frame.look_up = Some(seen_at(item(ask.project, zone, "instances", ask.name)));
    frame
}

/// The question that tells what became of a change: the thing itself.
fn seen_at(path: String) -> LookUpFrame {
    LookUpFrame {
        method: "GET".into(),
        path,
        ..LookUpFrame::default()
    }
}

pub fn stop(project: &str, zone: &str, name: &str, op_id: &Id) -> RequestFrame {
    let path = item(project, zone, "instances", name);
    let id = request_id(op_id);
    let stop = request(
        COMPUTE,
        "POST",
        format!("{path}/stop"),
        &[("requestId", &id)],
    );
    RequestFrame {
        look_up: Some(seen_at(path)),
        ..stop
    }
}

fn delete(path: String, op_id: &Id) -> RequestFrame {
    let id = request_id(op_id);
    RequestFrame {
        look_up: Some(seen_at(path.clone())),
        ..request(COMPUTE, "DELETE", path, &[("requestId", &id)])
    }
}

pub fn delete_instance(project: &str, zone: &str, name: &str, op_id: &Id) -> RequestFrame {
    delete(item(project, zone, "instances", name), op_id)
}

pub fn delete_disk(project: &str, zone: &str, name: &str, op_id: &Id) -> RequestFrame {
    delete(item(project, zone, "disks", name), op_id)
}

fn subscription(project: &str, budget: Budget, act: &str, body: &Value) -> RequestFrame {
    let path = format!(
        "/v1/projects/{project}/subscriptions/{}:{act}",
        budget.name()
    );
    with_body(request(PUBSUB, "POST", path, &[]), body)
}

pub fn pull(project: &str, budget: Budget) -> RequestFrame {
    subscription(project, budget, "pull", &json!({ "maxMessages": 20 }))
}

pub fn acknowledge(project: &str, budget: Budget, ids: &[String]) -> RequestFrame {
    subscription(project, budget, "acknowledge", &json!({ "ackIds": ids }))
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
    text(value, field)?
        .rsplit('/')
        .next()
        .filter(|end| plain(end))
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

fn listing<T>(
    far: &FarAnswer,
    what: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<Listing<T>> {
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

/// A machine as Google shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub zone: String,
    pub name: String,
    /// Its own number: no other machine has it, one made later under the same name neither.
    pub number: String,
    pub vault_tag: String,
    pub lease_tag: String,
    pub class: String,
    pub phase: BoxPhase,
    pub address: String,
    pub created: Option<Moment>,
    pub started: Option<Moment>,
    pub stopped: Option<Moment>,
}

fn machine(value: &Value) -> Option<Machine> {
    let address = value.pointer("/networkInterfaces/0/accessConfigs/0/natIP");
    Some(Machine {
        zone: last(value, "zone")?.to_owned(),
        name: text(value, "name")?.to_owned(),
        number: digits(value, "id")?,
        vault_tag: label_of(value, label::VAULT),
        lease_tag: label_of(value, label::LEASE),
        class: last(value, "machineType").unwrap_or_default().to_owned(),
        phase: match text(value, "status")? {
            "PROVISIONING" | "STAGING" | "REPAIRING" => BoxPhase::Starting,
            "RUNNING" => BoxPhase::Running,
            "STOPPED" | "SUSPENDED" | "TERMINATED" => BoxPhase::Stopped,
            "STOPPING" | "SUSPENDING" | "PENDING_STOP" => BoxPhase::Deleting,
            _ => BoxPhase::Unknown,
        },
        address: address
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        created: at(value, "creationTimestamp"),
        started: at(value, "lastStartTimestamp"),
        stopped: at(value, "lastStopTimestamp"),
    })
}

impl Machine {
    pub fn resource(&self, create_key: Id, original_effect: Id) -> ResourceRef {
        ResourceRef {
            kind: ResourceKind::Box,
            id: place_id(&self.zone, &self.name),
            incarnation: self.number.clone(),
            owner_tag: self.vault_tag.clone(),
            create_key,
            original_effect,
        }
    }

    pub fn seen(self) -> BoxObs {
        BoxObs {
            id: place_id(&self.zone, &self.name),
            incarnation: self.number,
            vault_tag: self.vault_tag,
            lease_tag: self.lease_tag,
            class: self.class,
            region: region_of(&self.zone).to_owned(),
            phase: self.phase,
            created_at: self.created,
            last_activity: None,
        }
    }
}

/// `us-central1` of `us-central1-a`.
pub fn region_of(zone: &str) -> &str {
    zone.rsplit_once('-').map_or(zone, |(region, _)| region)
}

pub fn machine_seen(far: &FarAnswer) -> Option<Machine> {
    machine(&body(far)?)
}

pub fn machines_seen(far: &FarAnswer) -> Option<Listing<Machine>> {
    listing(far, "instances", machine)
}

fn a_disk(value: &Value) -> Option<VolumeObs> {
    const GIB: u64 = 1 << 30;
    let size: u64 = text(value, "sizeGb")?.parse().ok()?;
    let users = value.get("users").and_then(Value::as_array);
    let bytes = size.checked_mul(GIB)?;
    Some(VolumeObs {
        id: place_id(last(value, "zone")?, text(value, "name")?),
        incarnation: digits(value, "id")?,
        vault_tag: label_of(value, label::VAULT),
        lease_tag: label_of(value, label::LEASE),
        bytes,
        bytes_max: Some(bytes),
        mounted: Some(users.is_some_and(|users| !users.is_empty())),
        // Each disk of ours was made with one machine, for that machine alone.
        scratch: !label_of(value, label::LEASE).is_empty(),
        created_at: at(value, "creationTimestamp"),
        last_used_at: at(value, "lastDetachTimestamp").or_else(|| at(value, "lastAttachTimestamp")),
    })
}

pub fn disk_seen(far: &FarAnswer) -> Option<VolumeObs> {
    a_disk(&body(far)?)
}

pub fn disks_seen(far: &FarAnswer) -> Option<Listing<VolumeObs>> {
    listing(far, "disks", a_disk)
}

/// Something Google did or does, for us or by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub kind: String,
    pub done: bool,
    /// It ended in an error, and changed nothing; for the project's quota, when that is why.
    pub failed: Option<Failure>,
    pub target: Option<String>,
    /// The zone and the name of what it is about.
    pub about: Option<(String, String)>,
    pub began: Option<Moment>,
    pub ended: Option<Moment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Quota,
    Other,
}

impl Operation {
    pub fn succeeded(&self) -> bool {
        self.done && self.failed.is_none()
    }
}

fn operation(value: &Value) -> Option<Operation> {
    let errors = value.pointer("/error/errors").and_then(Value::as_array);
    let quota = |one: &Value| text(one, "code").is_some_and(|code| code.contains("QUOTA"));
    let failed = match errors {
        Some(errors) if errors.iter().any(quota) => Some(Failure::Quota),
        _ => value.get("error").map(|_| Failure::Other),
    };
    let about = || {
        let mut parts = text(value, "targetLink")?.rsplit('/');
        let (name, _, zone) = (parts.next()?, parts.next()?, parts.next()?);
        (plain(name) && plain(zone)).then(|| (zone.to_owned(), name.to_owned()))
    };
    Some(Operation {
        kind: text(value, "operationType").unwrap_or_default().to_owned(),
        done: text(value, "status")? == "DONE",
        failed,
        target: digits(value, "targetId"),
        about: about(),
        began: at(value, "insertTime"),
        ended: at(value, "endTime"),
    })
}

pub fn operations_seen(far: &FarAnswer) -> Option<Listing<Operation>> {
    listing(far, "operations", operation)
}

/// What a create that Google took is known by.
pub enum Made {
    /// The operation that makes it.
    Making(Operation),
    /// The machine itself, as a question about the create finds it.
    Stands(Machine),
}

pub fn made(far: &FarAnswer) -> Option<Made> {
    let value = body(far)?;
    match text(&value, "kind")? {
        "compute#operation" => operation(&value).map(Made::Making),
        "compute#instance" => machine(&value).map(Made::Stands),
        _ => None,
    }
}

/// The billing account a project is on, and whether billing is on.
pub fn billing_seen(far: &FarAnswer) -> Option<(String, bool)> {
    let value = body(far)?;
    // Google leaves a field out that is empty or false.
    let on = match value.get("billingEnabled") {
        Some(on) => on.as_bool()?,
        None => false,
    };
    text(&value, "name")?;
    let account = text(&value, "billingAccountName").unwrap_or_default();
    Some((account.to_owned(), on))
}

/// One cost message, whole. Each is a reading of its budget's whole month: two are never added up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cost {
    pub budget: Budget,
    /// The billing account it is about, when it says one.
    pub billing_account: Option<String>,
    pub unit: Name,
    pub cost: u64,
    pub amount: u64,
    pub published: Moment,
}

pub struct Pulled {
    /// What each message acknowledges by, the ones that do not read too.
    pub ack_ids: Vec<String>,
    pub costs: Vec<Cost>,
    /// A message was there that does not read: a cost may stand in it.
    pub unread: bool,
}

pub fn pulled(far: &FarAnswer) -> Option<Pulled> {
    let value = body(far)?;
    let messages = match value.get("receivedMessages") {
        Some(messages) => messages.as_array()?.as_slice(),
        None => &[],
    };
    let mut out = Pulled {
        ack_ids: Vec::new(),
        costs: Vec::new(),
        unread: false,
    };
    for one in messages {
        out.ack_ids.push(text(one, "ackId")?.to_owned());
        match one.get("message").map(cost) {
            Some(Message::Cost(cost)) => out.costs.push(cost),
            Some(Message::OfAnotherBudget) => {}
            Some(Message::Unread) | None => out.unread = true,
        }
    }
    Some(out)
}

enum Message {
    Cost(Cost),
    OfAnotherBudget,
    Unread,
}

fn cost(message: &Value) -> Message {
    let data = text(message, "data").and_then(base64);
    let Some(said) = data.and_then(|data| serde_json::from_slice::<Value>(&data).ok()) else {
        return Message::Unread;
    };
    let Some(name) = text(&said, "budgetDisplayName") else {
        return Message::Unread;
    };
    let Some(budget) = Budget::ALL.into_iter().find(|one| one.name() == name) else {
        return Message::OfAnotherBudget;
    };
    let read = || {
        // The shortest text that is this number, read by its digits: nothing is worked out in floating point.
        let amount = |field: &str| money::decimal_up(&said.get(field)?.as_number()?.to_string(), 6);
        let unit = match text(&said, "currencyCode")? {
            "USD" => unit::USD_MICRO,
            "JPY" => unit::JPY_MICRO,
            _ => return None,
        };
        let account = message.pointer("/attributes/billingAccountId");
        Some(Cost {
            budget,
            billing_account: account.and_then(Value::as_str).map(str::to_owned),
            unit,
            cost: amount("costAmount")?,
            amount: amount("budgetAmount")?,
            published: at(message, "publishTime")?,
        })
    };
    read().map_or(Message::Unread, Message::Cost)
}

/// Standard base 64, padded or not.
fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0u32);
    for byte in text.trim_end_matches('=').bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}
