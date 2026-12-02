//! The GCE wire: the requests the pack makes of Compute Engine's REST interface (`compute/v1`) and the reading of
//! its answers. Pure: values in, values out. The shapes are GCE's published reference for `instances.insert`,
//! `instances.get`, `instances.delete` and `instances.aggregatedList` (an insert and a delete answer an Operation;
//! an existing name answers 409 `alreadyExists`; a quota answers 403 `quotaExceeded`; `scheduling.terminationTime`
//! with `instanceTerminationAction: STOP` is the end GCE enforces itself). A request built here names no login: the
//! body adds the handle of the account's kept login, and the broker places the value.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

/// The host every request of this wire goes to.
pub const HOST: &str = "compute.googleapis.com";

const API: &str = "/compute/v1/projects";

/// The table of request classes of this wire: one unambiguous row per request it shapes.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class: RequestClass| RequestShape { host: HOST.into(), method: method.into(), path: format!("{API}{path}"), class };
    RequestTable {
        shapes: vec![
            shape("GET", "/*/zones/*/instances/*", RequestClass::Read),
            shape("GET", "/*/aggregated/instances", RequestClass::Read),
            shape("GET", "/*/aggregated/operations", RequestClass::Read),
            shape("POST", "/*/zones/*/instances", RequestClass::Pay),
            shape("DELETE", "/*/zones/*/instances/*", RequestClass::Write),
        ],
    }
}

use super::{purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use serde_json::{Value, json};

/// The metadata key the pairing link rides under on a box.
pub const PAIRING_LINK_KEY: &str = "oneiron-pairing-link";
/// The label every box of the vault carries: the account's tag (see [`account_tag`]).
pub const VAULT_LABEL: &str = "oneiron-vault";
/// The label of the rate per second a box was rented at (the handed terms): what a look-up answers as its rate.
pub const RATE_LABEL: &str = "oneiron-rate";
/// The label of the key a box was made for (see [`key_label`]).
pub const KEY_LABEL: &str = "oneiron-key";
const TAG_HEX: usize = 40;

/// The box's name: made from gpu-jobs' key alone (the act's id it rents under), so the same key names the same box
/// whichever act asks, and GCE refuses a second create of it (409). GCE's names: `[a-z]([-a-z0-9]*[a-z0-9])?`, at
/// most 63 characters.
pub fn box_name(key: &Id) -> String {
    format!("oneiron-{}", &Id::of(purposes::BOX, &[key.as_bytes()]).to_hex()[..TAG_HEX])
}

/// The tag, the value of the label `oneiron-vault`: the fingerprint of the connected account's row (the world it
/// was connected in and the account's id), never the world's id. Until the core names the vault (need RP-2).
pub fn account_tag(world: &Id, account: &Id) -> String {
    Id::of(purposes::VAULT_TAG, &[world.as_bytes(), account.as_bytes()]).to_hex()[..TAG_HEX].to_string()
}

/// The alphabet of the port's key label: base32, lower case.
const LABEL_LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The value of the label `oneiron-key`: THE PORT'S `key_label` (NAMES[gpu-jobs], thirteenth issue): the key's 32
/// bytes in base32, lower case, no padding, 52 characters. A report hands exactly it back.
pub fn key_label(key: &Id) -> String {
    let bits: Vec<usize> = key.as_bytes().iter().flat_map(|byte| (0..8).rev().map(move |bit| usize::from(byte >> bit & 1))).collect();
    bits.chunks(5).map(|five| LABEL_LETTERS[five.iter().fold(0, |index, bit| index << 1 | bit) << (5 - five.len())] as char).collect()
}

/// The two labels a box of ours carries: a box is ours by them, never by its name alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    pub tag: String,
    pub key: String,
}

/// A request id GCE keeps for a repeat of the same create or delete (`requestId`, a UUID that is not all zero):
/// made from what names that one request.
pub fn request_id(parts: &[&[u8]]) -> String {
    let hex = Id::of(purposes::BOX, parts).to_hex();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// A GCE id of a project, a zone or a machine type, plain enough to stand as one segment of a path: lower-case
/// letters, digits and hyphens, a letter first, at most 63 characters.
pub fn plain_segment(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty() && bytes.len() <= 63 && bytes[0].is_ascii_lowercase() && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-') && !text.ends_with('-')
}

/// GCE takes a `terminationTime` from 30 seconds to 120 days after the create; the end asked (rounded down to the
/// second) must fall inside, else GCE cannot end the box by itself at `ends_at`.
pub fn end_is_enforceable(now: Moment, ends_at: Moment) -> bool {
    const LEAST_MS: u64 = 30_000;
    const MOST_MS: u64 = 120 * 24 * 3_600_000;
    let asked = ends_at.0 / 1000 * 1000;
    asked >= now.0.saturating_add(LEAST_MS) && asked <= now.0.saturating_add(MOST_MS)
}

/// The RFC 3339 moment of `scheduling.terminationTime`, to the second, rounded DOWN: the box ends no later than
/// `ends_at`. `None` for a moment no date holds.
pub fn termination_time(ends_at: Moment) -> Option<String> {
    let seconds = i64::try_from(ends_at.0 / 1000).ok()?;
    Some(chrono::DateTime::from_timestamp(seconds, 0)?.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn instance_path(project: &str, zone: &str, name: &str) -> String {
    format!("{API}/{project}/zones/{zone}/instances/{name}")
}

/// One box by its name.
pub fn get(project: &str, zone: &str, name: &str) -> RequestFrame {
    RequestFrame { host: HOST.into(), method: "GET".into(), path: instance_path(project, zone, name), ..RequestFrame::default() }
}

/// The boxes of the project across its zones whose name is `name` (at most one: a name is unique in a zone, and
/// the name is made from the key).
pub fn find(project: &str, name: &str) -> RequestFrame {
    let query = vec![("filter".to_string(), format!("name = \"{name}\""))];
    RequestFrame { host: HOST.into(), method: "GET".into(), path: format!("{API}/{project}/aggregated/instances"), query, ..RequestFrame::default() }
}

/// The boxes of the project across its zones that carry the vault's tag (the label `oneiron-vault`): the sweep's
/// listing, through the same route as [`find`].
pub fn find_tagged(project: &str, tag: &str) -> RequestFrame {
    let query = vec![("filter".to_string(), format!("labels.{VAULT_LABEL} = \"{tag}\""))];
    RequestFrame { host: HOST.into(), method: "GET".into(), path: format!("{API}/{project}/aggregated/instances"), query, ..RequestFrame::default() }
}

/// A box under the vault's tag, as the sweep lists it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TaggedBox {
    /// `zone/name`, as Up answers it.
    pub resource: String,
    /// The value of its label `oneiron-key` (empty when it has none).
    pub key_label: String,
    /// GCE's status, as GCE writes it.
    pub status: String,
}

/// The answer to [`find_tagged`]: every box that carries `tag` (read again here, not trusted to the filter), and
/// whether the listing is whole (no zone it could not reach, no next page). Not a listing: `None`.
pub fn read_tagged(answer: &FarAnswer, tag: &str) -> Option<(bool, Vec<TaggedBox>)> {
    let list = json_of(answer).filter(|_| answer.status == 200)?;
    let partial = list.get("unreachables").and_then(Value::as_array).is_some_and(|zones| !zones.is_empty()) || list.get("nextPageToken").is_some();
    let zones = list.get("items").and_then(Value::as_object)?;
    let label = |instance: &Value, name: &str| instance.pointer(&format!("/labels/{name}")).and_then(Value::as_str).unwrap_or_default().to_string();
    let boxes = zones
        .values()
        .filter_map(|zone| zone.get("instances").and_then(Value::as_array))
        .flatten()
        .filter(|instance| label(instance, VAULT_LABEL) == tag)
        .filter_map(|instance| {
            let (zone, name) = (last_segment(instance, "zone")?, instance.get("name").and_then(Value::as_str)?);
            Some(TaggedBox { resource: format!("{zone}/{name}"), key_label: label(instance, KEY_LABEL), status: instance.get("status").and_then(Value::as_str).unwrap_or_default().to_string() })
        })
        .collect();
    Some((!partial, boxes))
}

/// What a box is asked with.
pub struct BoxAsk<'a> {
    pub project: &'a str,
    pub zone: &'a str,
    pub name: &'a str,
    pub machine_type: &'a str,
    pub image: &'a str,
    pub spot: bool,
    pub ends_at: &'a str,
    pub labels: &'a Labels,
    /// The rate of the handed terms, kept on the box as its label `oneiron-rate`.
    pub rate: u64,
    /// The accelerators GCE attaches (`guestAccelerators`): the row's device kind and count, for a machine type that
    /// does not carry its own; none when `devices` is 0.
    pub device_kind: &'a str,
    pub devices: u32,
    pub link: &'a str,
    pub request_id: &'a str,
}

/// The create of a box: an end GCE enforces (`terminationTime`) that STOPS the box and keeps its disk
/// (CHOICE[GQ-4]); a GPU machine type stops at maintenance; the pairing link in its metadata. Its look-up is the
/// get of the box by its name.
pub fn insert(ask: &BoxAsk) -> RequestFrame {
    let model = if ask.spot { "SPOT" } else { "STANDARD" };
    let accelerators: Vec<Value> = match ask.devices {
        0 => Vec::new(),
        count => vec![json!({ "acceleratorType": format!("zones/{}/acceleratorTypes/{}", ask.zone, ask.device_kind), "acceleratorCount": count })],
    };
    let mut body = json!({
        "name": ask.name,
        "machineType": format!("zones/{}/machineTypes/{}", ask.zone, ask.machine_type),
        "labels": { VAULT_LABEL: ask.labels.tag, KEY_LABEL: ask.labels.key, RATE_LABEL: ask.rate.to_string() },
        "disks": [{ "boot": true, "autoDelete": true, "initializeParams": { "sourceImage": ask.image } }],
        "networkInterfaces": [{ "network": "global/networks/default", "accessConfigs": [{ "type": "ONE_TO_ONE_NAT", "name": "External NAT" }] }],
        "metadata": { "items": [{ "key": PAIRING_LINK_KEY, "value": ask.link }] },
        "scheduling": { "provisioningModel": model, "instanceTerminationAction": "STOP", "terminationTime": ask.ends_at, "onHostMaintenance": "TERMINATE", "automaticRestart": false },
    });
    if !accelerators.is_empty() {
        body["guestAccelerators"] = Value::Array(accelerators);
    }
    RequestFrame {
        host: HOST.into(),
        method: "POST".into(),
        path: format!("{API}/{}/zones/{}/instances", ask.project, ask.zone),
        query: vec![("requestId".into(), ask.request_id.into())],
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&body).expect("plain JSON"),
        look_up: Some(LookUpFrame { method: "GET".into(), path: instance_path(ask.project, ask.zone, ask.name), ..LookUpFrame::default() }),
        ..RequestFrame::default()
    }
}

/// The delete of a box. Its look-up is the get of the box by its name.
pub fn delete(project: &str, zone: &str, name: &str, request_id: &str) -> RequestFrame {
    let path = instance_path(project, zone, name);
    RequestFrame {
        host: HOST.into(),
        method: "DELETE".into(),
        path: path.clone(),
        query: vec![("requestId".into(), request_id.into())],
        look_up: Some(LookUpFrame { method: "GET".into(), path, ..LookUpFrame::default() }),
        ..RequestFrame::default()
    }
}

/// Where a box stands by GCE's status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// PROVISIONING, STAGING or REPAIRING: on its way up, not up.
    Starting,
    /// RUNNING.
    Running,
    /// Stopping, stopped, suspended or terminated.
    Ended,
}

/// What GCE says of a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// It holds the box, with our two labels: its zone, its class (machine type), its status, and the rate it was
    /// rented at (its label `oneiron-rate`; `None` when the label does not read).
    /// `stopped_ms`: the instance's `lastStopTimestamp` while it is stopped (where its machine stopped billing).
    Box { zone: String, class: String, status: Status, rate: Option<u64>, stopped_ms: Option<u64> },
    /// A box of that name stands without our labels: not ours, never adopted, never deleted.
    NotOurs,
    /// It answers that no box of that name is there (404 to a get; a full listing without it).
    NotThere,
    /// The answer does not say.
    CannotTell,
}

fn json_of(answer: &FarAnswer) -> Option<Value> {
    serde_json::from_slice(&answer.body).ok()
}

fn last_segment(instance: &Value, field: &str) -> Option<String> {
    instance.get(field).and_then(Value::as_str).and_then(|link| link.rsplit('/').next()).filter(|segment| plain_segment(segment)).map(str::to_string)
}

/// The box an instance's JSON describes: ours only when it carries both labels; its zone and its class (the last
/// segments of its `zone` and `machineType` links) and its status.
fn seen_instance(instance: &Value, labels: &Labels) -> Seen {
    let label = |name: &str| instance.pointer(&format!("/labels/{name}")).and_then(Value::as_str);
    if label(VAULT_LABEL) != Some(labels.tag.as_str()) || label(KEY_LABEL) != Some(labels.key.as_str()) {
        return Seen::NotOurs;
    }
    let status = match instance.get("status").and_then(Value::as_str) {
        Some("PROVISIONING" | "STAGING" | "REPAIRING") => Some(Status::Starting),
        Some("RUNNING") => Some(Status::Running),
        Some("STOPPING" | "STOPPED" | "SUSPENDING" | "SUSPENDED" | "TERMINATED") => Some(Status::Ended),
        _ => None,
    };
    let rate = label(RATE_LABEL).and_then(|rate| rate.parse::<u64>().ok());
    match (last_segment(instance, "zone"), status) {
        (Some(zone), Some(status)) => {
            let stopped_ms = time_ms(instance, "lastStopTimestamp").filter(|_| status == Status::Ended);
            Seen::Box { zone, class: last_segment(instance, "machineType").unwrap_or_default(), status, rate, stopped_ms }
        }
        _ => Seen::CannotTell,
    }
}

/// The answer to [`get`].
pub fn read_get(answer: &FarAnswer, labels: &Labels) -> Seen {
    match answer.status {
        200 => json_of(answer).map_or(Seen::CannotTell, |instance| seen_instance(&instance, labels)),
        404 => Seen::NotThere,
        _ => Seen::CannotTell,
    }
}

/// The answer to [`find`]: `items` maps each zone to its `instances`. A listing that names a zone it could not
/// reach (`unreachables`), or that has a next page, does not prove the box is not there.
pub fn read_find(answer: &FarAnswer, name: &str, labels: &Labels) -> Seen {
    let Some(list) = json_of(answer).filter(|_| answer.status == 200) else { return Seen::CannotTell };
    let partial = list.get("unreachables").and_then(Value::as_array).is_some_and(|zones| !zones.is_empty()) || list.get("nextPageToken").is_some();
    // A 200 with no listing proves nothing.
    let Some(zones) = list.get("items").and_then(Value::as_object) else { return Seen::CannotTell };
    let instances = zones.values().filter_map(|zone| zone.get("instances").and_then(Value::as_array)).flatten();
    match instances.into_iter().find(|instance| instance.get("name").and_then(Value::as_str) == Some(name)) {
        Some(instance) => seen_instance(instance, labels),
        None if partial => Seen::CannotTell,
        None => Seen::NotThere,
    }
}

/// The operations of the project whose `clientOperationId` is `request_id` (GCE writes a request's `requestId` there),
/// across its zones: how a create or a delete of ours stands, read by the request's own id.
pub fn operations(project: &str, request_id: &str) -> RequestFrame {
    let query = vec![("filter".to_string(), format!("clientOperationId = \"{request_id}\""))];
    RequestFrame { host: HOST.into(), method: "GET".into(), path: format!("{API}/{project}/aggregated/operations"), query, ..RequestFrame::default() }
}

/// How an operation of ours stands at GCE.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    /// GCE holds no operation of that request id (a whole listing).
    None,
    /// PENDING or RUNNING: not done; the box's absence or presence proves nothing yet.
    NotDone,
    /// DONE with no error: when GCE took the request (`insertTime`) and when it ended (`endTime`), in ms since the
    /// epoch, where it gives them.
    Done { inserted_ms: Option<u64>, ended_ms: Option<u64> },
    /// DONE with an error, read as this pack's word: nothing was made or deleted.
    Failed(Name),
    /// The answer does not say (not 200, a body that does not read, a listing with a zone it could not reach or a
    /// next page, an operation with no status this reads).
    CannotTell,
}

/// The `code` of an operation's error (`error.errors[].code`).
fn error_code(operation: &Value, code: &str) -> bool {
    operation.pointer("/error/errors").and_then(Value::as_array).is_some_and(|errors| errors.iter().any(|error| error.get("code").and_then(Value::as_str) == Some(code)))
}

/// An RFC 3339 time of an operation, in ms since the epoch.
fn time_ms(operation: &Value, field: &str) -> Option<u64> {
    let time = chrono::DateTime::parse_from_rfc3339(operation.get(field)?.as_str()?).ok()?;
    u64::try_from(time.timestamp_millis()).ok()
}

/// One Operation's JSON.
pub fn read_operation(operation: &Value) -> Operation {
    match operation.get("status").and_then(Value::as_str) {
        Some("PENDING" | "RUNNING") => Operation::NotDone,
        Some("DONE") if error_code(operation, "QUOTA_EXCEEDED") => Operation::Failed(words::QUOTA),
        Some("DONE") if operation.get("error").is_some() => Operation::Failed(words::PROVIDER_REFUSED),
        Some("DONE") => Operation::Done { inserted_ms: time_ms(operation, "insertTime"), ended_ms: time_ms(operation, "endTime") },
        _ => Operation::CannotTell,
    }
}

/// The 2xx answer to [`insert`]: the Operation GCE accepted (`compute#operation`), read as one; `None` when it is not
/// one.
pub fn read_insert(answer: &FarAnswer) -> Option<Operation> {
    let operation = json_of(answer).filter(|op| op.get("kind").and_then(Value::as_str) == Some("compute#operation"))?;
    Some(read_operation(&operation))
}

/// The answer to [`operations`]: only a whole listing proves there is none.
pub fn read_operations(answer: &FarAnswer, request_id: &str) -> Operation {
    let Some(list) = json_of(answer).filter(|_| answer.status == 200) else { return Operation::CannotTell };
    let partial = list.get("unreachables").and_then(Value::as_array).is_some_and(|zones| !zones.is_empty()) || list.get("nextPageToken").is_some();
    let Some(zones) = list.get("items").and_then(Value::as_object) else { return Operation::CannotTell };
    let mut ours = zones.values().filter_map(|zone| zone.get("operations").and_then(Value::as_array)).flatten();
    match ours.find(|op| op.get("clientOperationId").and_then(Value::as_str) == Some(request_id)) {
        Some(op) => read_operation(op),
        None if partial => Operation::CannotTell,
        None => Operation::None,
    }
}

/// The word of GCE's refusal of a request by its status and JSON error (`error.errors[].reason`): 401 the login
/// ended; 403 `quotaExceeded` the quota; anything else refused.
pub fn refusal_word(answer: &FarAnswer) -> Name {
    let reason = |wanted: &str| json_of(answer).and_then(|body| body.pointer("/error/errors").and_then(Value::as_array).cloned()).is_some_and(|errors| errors.iter().any(|error| error.get("reason").and_then(Value::as_str) == Some(wanted)));
    match answer.status {
        401 => words::LOGIN_REFUSED,
        403 if reason("quotaExceeded") => words::QUOTA,
        _ => words::PROVIDER_REFUSED,
    }
}
