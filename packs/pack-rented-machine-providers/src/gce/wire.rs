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
            shape("POST", "/*/zones/*/instances", RequestClass::Pay),
            shape("DELETE", "/*/zones/*/instances/*", RequestClass::Write),
        ],
    }
}

use super::{purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use serde_json::{Value, json};

/// The metadata key the pairing link rides under on a box.
pub const PAIRING_LINK_KEY: &str = "oneiron-pairing-link";
/// The label every box of the vault carries, and its value's length.
pub const VAULT_LABEL: &str = "oneiron-vault";
const TAG_HEX: usize = 40;

/// The box's name: made from gpu-jobs' key alone (the act's id it rents under), so the same key names the same box
/// whichever act asks, and GCE refuses a second create of it (409). GCE's names: `[a-z]([-a-z0-9]*[a-z0-9])?`, at
/// most 63 characters.
pub fn box_name(key: &Id) -> String {
    format!("oneiron-{}", &Id::of(purposes::BOX, &[key.as_bytes()]).to_hex()[..TAG_HEX])
}

/// The vault's tag, the value of the label `oneiron-vault`: a fingerprint of the place's world, never the world's id.
pub fn vault_tag(place: &Place) -> String {
    Id::of(purposes::VAULT_TAG, &[place.world.as_bytes()]).to_hex()[..TAG_HEX].to_string()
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

/// What a box is asked with.
pub struct BoxAsk<'a> {
    pub project: &'a str,
    pub zone: &'a str,
    pub name: &'a str,
    pub machine_type: &'a str,
    pub image: &'a str,
    pub spot: bool,
    pub ends_at: &'a str,
    pub tag: &'a str,
    pub link: &'a str,
    pub request_id: &'a str,
}

/// The create of a box: an end GCE enforces (`terminationTime`) that STOPS the box and keeps its disk
/// (CHOICE[GQ-4]); a GPU machine type stops at maintenance; the pairing link in its metadata. Its look-up is the
/// get of the box by its name.
pub fn insert(ask: &BoxAsk) -> RequestFrame {
    let model = if ask.spot { "SPOT" } else { "STANDARD" };
    let body = json!({
        "name": ask.name,
        "machineType": format!("zones/{}/machineTypes/{}", ask.zone, ask.machine_type),
        "labels": { VAULT_LABEL: ask.tag },
        "disks": [{ "boot": true, "autoDelete": true, "initializeParams": { "sourceImage": ask.image } }],
        "networkInterfaces": [{ "network": "global/networks/default", "accessConfigs": [{ "type": "ONE_TO_ONE_NAT", "name": "External NAT" }] }],
        "metadata": { "items": [{ "key": PAIRING_LINK_KEY, "value": ask.link }] },
        "scheduling": { "provisioningModel": model, "instanceTerminationAction": "STOP", "terminationTime": ask.ends_at, "onHostMaintenance": "TERMINATE", "automaticRestart": false },
    });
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

/// What GCE says of a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// It holds the box: its zone, and whether it runs (or is on its way to) or has ended.
    Box { zone: String, running: bool },
    /// It answers that no box of that name is there (404 to a get; a full listing without it).
    NotThere,
    /// The answer does not say.
    CannotTell,
}

fn json_of(answer: &FarAnswer) -> Option<Value> {
    serde_json::from_slice(&answer.body).ok()
}

/// The box an instance's JSON describes: its zone (the last segment of its `zone` link) and its status.
fn seen_instance(instance: &Value) -> Seen {
    let zone = instance.get("zone").and_then(Value::as_str).and_then(|link| link.rsplit('/').next()).filter(|zone| plain_segment(zone));
    let status = instance.get("status").and_then(Value::as_str);
    match (zone, status) {
        // GCE's statuses: on the way up or up, and REPAIRING; every other one has stopped or is stopping.
        (Some(zone), Some(status)) => Seen::Box { zone: zone.to_string(), running: matches!(status, "PROVISIONING" | "STAGING" | "RUNNING" | "REPAIRING") },
        _ => Seen::CannotTell,
    }
}

/// The answer to [`get`].
pub fn read_get(answer: &FarAnswer) -> Seen {
    match answer.status {
        200 => json_of(answer).map_or(Seen::CannotTell, |instance| seen_instance(&instance)),
        404 => Seen::NotThere,
        _ => Seen::CannotTell,
    }
}

/// The answer to [`find`]: `items` maps each zone to its `instances`. A listing that names a zone it could not
/// reach (`unreachables`), or that has a next page, does not prove the box is not there.
pub fn read_find(answer: &FarAnswer, name: &str) -> Seen {
    let Some(list) = json_of(answer).filter(|_| answer.status == 200) else { return Seen::CannotTell };
    let partial = list.get("unreachables").and_then(Value::as_array).is_some_and(|zones| !zones.is_empty()) || list.get("nextPageToken").is_some();
    let instances = list.get("items").and_then(Value::as_object).into_iter().flat_map(|zones| zones.values()).filter_map(|zone| zone.get("instances").and_then(Value::as_array)).flatten();
    match instances.into_iter().find(|instance| instance.get("name").and_then(Value::as_str) == Some(name)) {
        Some(instance) => seen_instance(instance),
        None if partial => Seen::CannotTell,
        None => Seen::NotThere,
    }
}

/// How GCE answered a create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateRead {
    /// It took it: an operation with no error, the box itself (the look-up's answer), or 409: a box of that name
    /// is there already (one key, one box).
    Taken,
    /// It refused it, with this pack's word: nothing was made.
    Refused(Name),
    /// The answer does not say (a 5xx, or a body that does not read).
    CannotTell,
}

/// The `reason` of GCE's error answer (`error.errors[].reason`), or the `code` of an operation's error
/// (`error.errors[].code`).
fn error_says(body: &Value, field: &str, what: &str) -> bool {
    body.pointer("/error/errors").and_then(Value::as_array).is_some_and(|errors| errors.iter().any(|error| error.get(field).and_then(Value::as_str) == Some(what)))
}

/// The answer to [`insert`], or the answer that stands for it.
pub fn read_create(answer: &FarAnswer) -> CreateRead {
    let body = json_of(answer).unwrap_or(Value::Null);
    match answer.status {
        // An operation done at once carries its error (`QUOTA_EXCEEDED` among them) in its own body.
        200..=299 if error_says(&body, "code", "QUOTA_EXCEEDED") => CreateRead::Refused(words::QUOTA),
        200..=299 if body.get("error").is_some() => CreateRead::Refused(words::PROVIDER_REFUSED),
        200..=299 => CreateRead::Taken,
        409 => CreateRead::Taken,
        403 if error_says(&body, "reason", "quotaExceeded") => CreateRead::Refused(words::QUOTA),
        401 => CreateRead::Refused(words::LOGIN_REFUSED),
        400..=499 => CreateRead::Refused(words::PROVIDER_REFUSED),
        _ => CreateRead::CannotTell,
    }
}
