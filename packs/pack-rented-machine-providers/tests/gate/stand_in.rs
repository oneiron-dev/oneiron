//! A GCE-shaped stand-in on this machine's loopback, and the vault that reaches it. The shapes are GCE's published
//! reference for `compute/v1`: `instances.insert` answers an Operation (`compute#operation`), a name that exists
//! answers 409 `alreadyExists`, an exhausted quota 403 `quotaExceeded`, `instances.get` the Instance or 404
//! `notFound`, `instances.delete` an Operation, `instances.aggregatedList` its `items` by zone,
//! `zoneOperations.aggregatedList` the operations whose `clientOperationId` is a request's `requestId`; the issuer is
//! a token endpoint that takes a refresh grant. Every login is made up; nothing leaves the machine.

use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::Handle;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::renewal::RenewalClient;
use pack_rented_machine_providers::gce::forms::{AccountSeen, ConnectArgs};
use pack_rented_machine_providers::gce::{body::account_id, keys, verbs, wire, wire::HOST};
use proofs_host::{Answer, Build, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("rented.gce.gate_test");
pub const ISSUER: &str = "oauth2.googleapis.com";
pub const PROJECT: &str = "example-project-1";
pub const ZONE: &str = "us-central1-a";
pub const IMAGE: &str = "projects/example-images/global/images/oneiron-box-1";
/// Made-up logins: never a real token.
pub const REFRESH: &[u8] = b"stand-in-refresh-0001";
/// A made-up OAuth client of the issuer (Google's refresh names the client by `client_id` and `client_secret`).
pub const CLIENT_ID: &str = "stand-in-client-0001.apps.example.invalid";
pub const CLIENT_SECRET: &[u8] = b"stand-in-client-secret-0001";
pub const SHORT_LIVED: &str = "stand-in-access-";

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn a_key(what: &str) -> Id {
    Id::of(TEST, &[what.as_bytes()])
}

/// The far side: the boxes of one project, and what it was asked.
#[derive(Default)]
pub struct Gce {
    pub instances: BTreeMap<String, Value>,
    pub inserts: Vec<Value>,
    pub deletes: usize,
    pub quota_left: Option<u32>,
    /// Every operation, keyed by its request's `requestId` (its `clientOperationId`).
    pub operations: BTreeMap<String, Value>,
    /// GCE's clock, in seconds since the epoch: an operation's `insertTime` and `endTime` (Operation, GCE's reference).
    pub clock_s: i64,
    /// How many of the next deletes GCE takes and then fails (the box stands).
    pub fail_deletes: u32,
    issued: u32,
}

/// The labels a box of `key` carries under the account connected at home.
pub fn our_labels(key: &Id) -> Value {
    json!({ wire::VAULT_LABEL: wire::account_tag(&home().world, &Vault::account()), wire::KEY_LABEL: wire::key_label(key), wire::RATE_LABEL: "3" })
}

impl Gce {
    /// A box that stands at GCE under `name`, running, with `labels`, in the stand-in's zone.
    pub fn holds(&mut self, name: &str, labels: Value) {
        let instance = json!({ "kind": "compute#instance", "id": "987654321", "name": name, "zone": format!("https://www.googleapis.com/compute/v1/projects/{PROJECT}/zones/{ZONE}"), "machineType": format!("https://www.googleapis.com/compute/v1/projects/{PROJECT}/zones/{ZONE}/machineTypes/g2-standard-8"), "status": "RUNNING", "labels": labels });
        self.instances.insert(name.to_string(), instance);
    }

    /// The box of `key` as an earlier act of ours made it: our labels, and its create's operation done.
    pub fn holds_ours(&mut self, key: &Id) {
        self.holds(&wire::box_name(key), our_labels(key));
        let id = wire::request_id(&[b"insert", key.as_bytes()]);
        let mut op = operation("insert", ZONE, &wire::box_name(key), &id, self.clock_s);
        op["status"] = json!("DONE");
        op["endTime"] = json!(rfc3339(self.clock_s));
        self.operations.insert(id, op);
    }

    /// GCE stops a box by itself (a spot box taken back, or the end it enforces).
    pub fn stops(&mut self, name: &str) {
        if let Some(instance) = self.instances.get_mut(name) {
            instance["status"] = json!("TERMINATED");
            instance["lastStopTimestamp"] = json!(rfc3339(self.clock_s));
        }
    }
}

fn error(code: u16, reason: &str, message: &str) -> Answer {
    Answer::new(code, json!({ "error": { "code": code, "message": message, "errors": [{ "message": message, "domain": "global", "reason": reason }] } }).to_string())
}

fn rfc3339(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0).expect("a time").to_rfc3339_opts(chrono::SecondsFormat::Millis, false)
}

fn operation(kind: &str, zone: &str, name: &str, request_id: &str, at: i64) -> Value {
    json!({ "kind": "compute#operation", "insertTime": rfc3339(at), "startTime": rfc3339(at), "id": "1234567890", "name": format!("operation-{kind}-{name}"), "clientOperationId": request_id, "zone": format!("https://www.googleapis.com/compute/v1/projects/{PROJECT}/zones/{zone}"), "operationType": kind, "targetLink": format!("https://www.googleapis.com/compute/v1/projects/{PROJECT}/zones/{zone}/instances/{name}"), "status": "RUNNING", "progress": 0 })
}

/// The operation is answered RUNNING and listed DONE afterwards (the stand-in applies it at once).
fn answer_and_list(far: &mut Gce, op: Value) -> Answer {
    let mut done = op.clone();
    done["status"] = json!("DONE");
    done["endTime"] = json!(rfc3339(far.clock_s));
    if let Some(id) = op["clientOperationId"].as_str() {
        far.operations.insert(id.to_string(), done);
    }
    Answer::new(200, op.to_string())
}

/// `/compute/v1/projects/{project}/zones/{zone}/instances[/{name}]`: the zone and the name.
/// `/compute/v1/projects/{project}/...`: the project. The stand-in holds the boxes of one project; another the login
/// reaches holds none (GCE matches every path's project).
fn project_of(seen: &Seen) -> String {
    seen.path.split('?').next().unwrap_or_default().split('/').nth(4).unwrap_or_default().to_string()
}

/// What GCE answers for a project that holds nothing: an empty listing, else 404.
fn empty_project(seen: &Seen) -> Answer {
    let project = project_of(seen);
    match seen.path.contains("/aggregated/") {
        true => Answer::new(200, json!({ "items": { format!("zones/{ZONE}"): { "warning": { "code": "NO_RESULTS_ON_PAGE" } } } }).to_string()),
        false => error(404, "notFound", &format!("The resource 'projects/{project}' holds no such resource")),
    }
}

fn parts(seen: &Seen) -> (String, Option<String>) {
    let path = seen.path.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = path.split('/').collect();
    (segments.get(6).unwrap_or(&"").to_string(), segments.get(8).map(|name| name.to_string()))
}

fn query(seen: &Seen, name: &str) -> Option<String> {
    let query = seen.path.split_once('?')?.1;
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| v.replace("%20", " ").replace("%22", "\"").replace("%3D", "=").replace('+', " ")))
}

/// The issuer: a token endpoint of its own, on a service of its own (the login's value goes there alone).
pub fn issuer_routes(far: &Arc<Mutex<Gce>>) -> Vec<Route> {
    let issuer = far.clone();
    vec![Route::new("POST", "/token", move |seen| {
        // Google's token endpoint: a form with exactly these fields for a refresh by a confidential client.
        let body = String::from_utf8_lossy(&seen.body).to_string();
        let fields: BTreeMap<&str, &str> = body.split('&').filter_map(|pair| pair.split_once('=')).collect();
        let text = |bytes: &'static [u8]| std::str::from_utf8(bytes).expect("text");
        let wanted = BTreeMap::from([("grant_type", "refresh_token"), ("refresh_token", text(REFRESH)), ("client_id", CLIENT_ID), ("client_secret", text(CLIENT_SECRET))]);
        if fields != wanted || seen.header("content-type") != Some("application/x-www-form-urlencoded") {
            return Answer::new(400, json!({ "error": "invalid_grant", "error_description": "Bad Request" }).to_string());
        }
        let mut far = issuer.lock().expect("the stand-in");
        far.issued += 1;
        Answer::new(200, json!({ "access_token": format!("{SHORT_LIVED}{:04}", far.issued), "expires_in": 3599, "token_type": "Bearer" }).to_string())
    })]
}

/// GCE's compute interface.
pub fn routes(far: &Arc<Mutex<Gce>>) -> Vec<Route> {
    let guarded = |far: &Arc<Mutex<Gce>>, answer: fn(&mut Gce, &Seen) -> Answer| {
        let far = far.clone();
        move |seen: &Seen| {
            if !seen.header("authorization").is_some_and(|value| value.starts_with(&format!("Bearer {SHORT_LIVED}"))) {
                return error(401, "authError", "Request had invalid authentication credentials.");
            }
            if project_of(seen) != PROJECT {
                return empty_project(seen);
            }
            answer(&mut far.lock().expect("the stand-in"), seen)
        }
    };
    vec![
        Route::new("POST", "/compute/v1/projects/*", guarded(far, |far, seen| {
            let (zone, _) = parts(seen);
            let body: Value = serde_json::from_slice(&seen.body).unwrap_or(Value::Null);
            let name = body["name"].as_str().unwrap_or_default().to_string();
            far.inserts.push(body.clone());
            let id = query(seen, "requestId").unwrap_or_default();
            if let Some(op) = far.operations.get(&id).cloned() {
                return Answer::new(200, op.to_string());
            }
            if far.instances.contains_key(&name) {
                return error(409, "alreadyExists", &format!("The resource 'projects/{PROJECT}/zones/{zone}/instances/{name}' already exists"));
            }
            if far.quota_left == Some(0) {
                return error(403, "quotaExceeded", "Quota 'GPUS_ALL_REGIONS' exceeded. Limit: 0.0 globally.");
            }
            far.quota_left = far.quota_left.map(|n| n - 1);
            let instance = json!({ "kind": "compute#instance", "id": "987654321", "name": name, "zone": format!("https://www.googleapis.com/compute/v1/projects/{PROJECT}/zones/{zone}"), "machineType": body["machineType"], "status": "RUNNING", "labels": body["labels"], "scheduling": body["scheduling"] });
            far.instances.insert(name.clone(), instance);
            let at = far.clock_s;
            answer_and_list(far, operation("insert", &zone, &name, &id, at))
        })),
        Route::new("GET", "/compute/v1/projects/*", guarded(far, |far, seen| {
            if seen.path.contains("/aggregated/operations") {
                let wanted = query(seen, "filter").and_then(|filter| filter.split('"').nth(1).map(str::to_string)).unwrap_or_default();
                let items = match far.operations.get(&wanted) {
                    Some(op) => json!({ format!("zones/{ZONE}"): { "operations": [op] } }),
                    None => json!({ format!("zones/{ZONE}"): { "warning": { "code": "NO_RESULTS_ON_PAGE" } } }),
                };
                return Answer::new(200, json!({ "kind": "compute#operationAggregatedList", "items": items }).to_string());
            }
            if seen.path.contains("/aggregated/instances") {
                let wanted = query(seen, "filter").and_then(|filter| filter.split('"').nth(1).map(str::to_string)).unwrap_or_default();
                // GCE's filter: by the name, or by a label (`labels.<key> = "<value>"`).
                let filter = query(seen, "filter").unwrap_or_default();
                let by_label = filter.strip_prefix("labels.").and_then(|rest| rest.split(' ').next()).map(str::to_string);
                let found: Vec<&Value> = far.instances.values().filter(|instance| match &by_label { Some(label) => instance["labels"][label.as_str()] == json!(wanted), None => instance["name"] == json!(wanted) }).collect();
                let items = if found.is_empty() { json!({ format!("zones/{ZONE}"): { "warning": { "code": "NO_RESULTS_ON_PAGE" } } }) } else { json!({ format!("zones/{ZONE}"): { "instances": found } }) };
                return Answer::new(200, json!({ "kind": "compute#instanceAggregatedList", "items": items }).to_string());
            }
            let (zone, name) = parts(seen);
            // A box is found only in its own zone.
            match far.instances.get(name.as_deref().unwrap_or_default()).filter(|instance| instance["zone"].as_str().is_some_and(|link| link.ends_with(&format!("/zones/{zone}")))) {
                Some(instance) => Answer::new(200, instance.to_string()),
                None => error(404, "notFound", &format!("The resource 'projects/{PROJECT}/zones/{zone}/instances/{}' was not found", name.unwrap_or_default())),
            }
        })),
        Route::new("DELETE", "/compute/v1/projects/*", guarded(far, |far, seen| {
            let (zone, name) = parts(seen);
            let name = name.unwrap_or_default();
            far.deletes += 1;
            let id = query(seen, "requestId").unwrap_or_default();
            // GCE answers a repeat of a request id it knows with that request's operation, and does nothing again.
            if let Some(op) = far.operations.get(&id).cloned() {
                return Answer::new(200, op.to_string());
            }
            if far.fail_deletes > 0 && far.instances.contains_key(&name) {
                far.fail_deletes -= 1;
                let mut failed = operation("delete", &zone, &name, &id, far.clock_s);
                failed["status"] = json!("DONE");
                failed["error"] = json!({ "errors": [{ "code": "RESOURCE_NOT_READY", "message": "The resource is not ready" }] });
                far.operations.insert(id, failed.clone());
                return Answer::new(200, failed.to_string());
            }
            match far.instances.remove(&name) {
                Some(_) => {
                    let at = far.clock_s;
                    answer_and_list(far, operation("delete", &zone, &name, &id, at))
                }
                None => error(404, "notFound", &format!("The resource 'projects/{PROJECT}/zones/{zone}/instances/{name}' was not found")),
            }
        })),
    ]
}

/// One machine with one vault whose build carries the GCE pack and the calling pack, and the stand-in it reaches.
pub struct Vault {
    vault: proofs_host::Vault,
    /// GCE's compute interface.
    pub service: Service,
    /// The issuer of short-lived logins.
    pub issuer: Service,
    pub far: Arc<Mutex<Gce>>,
}

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &proofs_host::Vault {
        &self.vault
    }
}

impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.vault
    }
}

impl Vault {
    /// Both packs installed by the Owner's `pack.install` and a tick each; nothing by hand.
    pub fn installed() -> Vault {
        Vault::installed_beside(crate::calling_pack::declaration(), crate::calling_pack::body())
    }

    /// This pack and the REAL offerer of `gpu.rent` (pack-gpu-jobs, landed), each installed by `pack.install`.
    pub fn with_the_real_offerer() -> Vault {
        Vault::installed_beside(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
    }

    fn installed_beside(offerer: core_pack_api::Declaration, offerer_body: impl core_pack_api::CompiledBody + Send + Sync + 'static) -> Vault {
        let far = Arc::new(Mutex::new(Gce::default()));
        let (service, issuer) = (Service::start(routes(&far)), Service::start(issuer_routes(&far)));
        let build = Build::default()
            .with_pack(pack_rented_machine_providers::declaration(), pack_rented_machine_providers::body())
            .with_pack(offerer.clone(), offerer_body)
            .reaching(HOST, &service)
            .reaching(ISSUER, &issuer);
        let mut vault = Vault { vault: proofs_host::Vault::open(build), service, issuer, far };
        vault.vault.install(&pack_rented_machine_providers::declaration());
        vault.vault.install(&offerer);
        vault
    }

    pub fn account() -> Id {
        account_id(PROJECT)
    }

    /// The Owner keeps the account's login (one that renews itself at the issuer, by a confidential client whose secret
    /// the Owner keeps too) with the core's own verb, bound to
    /// GCE's compute host for the three entries that use it, and connects the account at the home world.
    pub fn connect(&mut self) -> AccountSeen {
        self.connect_project(PROJECT)
    }

    /// The same, for the account of `project`.
    pub fn connect_project(&mut self, project: &str) -> AccountSeen {
        self.connect_bound(project, &[verbs::BOX_SWEEP])
    }

    /// The same, with the login bound for Up, Down, the look-up and the listing, and for the `more` purposes only (an
    /// account connected before the sweep existed has no binding for it).
    pub fn connect_bound(&mut self, project: &str, more: &[Name]) -> AccountSeen {
        let account = account_id(project);
        let purposes = [verbs::UP, verbs::DOWN, verbs::LOOK_UP, verbs::BOX_LIST].into_iter().chain(more.iter().cloned());
        let bindings = purposes.map(|purpose| Binding { account, destination: Destination { host: HOST.into(), subdomains: false }, purpose }).collect();
        let issuer = Destination { host: ISSUER.into(), subdomains: false };
        let client: PutDone = self.owner(Name::new("secret.put"), &PutArgs { bindings: Vec::new(), placement: Placement::ClientSecret { issuer: issuer.clone() }, paid: false, value: CLIENT_SECRET.to_vec() }, core_vault::log::log_place());
        let client = RenewalClient::Confidential { id: CLIENT_ID.into(), secret: Handle(client.secret) };
        let placement = Placement::BearerRenewedByClient { issuer, path: "/token".into(), client };
        let kept: PutDone = self.owner(Name::new("secret.put"), &PutArgs { bindings, placement, paid: false, value: REFRESH.to_vec() }, core_vault::log::log_place());
        self.owner(verbs::ACCOUNT_CONNECT, &ConnectArgs { project: project.into(), login: kept.secret.0 }, home())
    }

    /// The Owner offers one class at one region (`ends`: GCE can end its boxes) and sets the boot image.
    pub fn offer(&mut self, ends: bool) {
        use core_pack_api::decls::setting::Value as V;
        let fields: BTreeMap<String, V> = [
            ("rate", V::Int(3)),
            ("disk_rate", V::Int(1)),
            ("zone", V::Text(ZONE.into())),
            ("spot", V::Bool(true)),
            ("ends", V::Bool(ends)),
            ("startup_ms", V::Int(60_000)),
            ("teardown_ms", V::Int(30_000)),
            ("rounding_ms", V::Int(60_000)),
            ("threads", V::Int(8)),
            ("memory_mib", V::Int(32_768)),
            ("device_kind", V::Text("gpu.l4".into())),
            ("devices", V::Int(1)),
            ("reason", V::Text("the stand-in's price list".into())),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let regions = BTreeMap::from([("us-central1".to_string(), V::Map(fields))]);
        let classes = V::Map(BTreeMap::from([("g2-standard-8".to_string(), V::Map(regions))]));
        proofs_host::done(self.set(None, keys::CLASSES, classes), &Name::new("setting.set"));
        proofs_host::done(self.set(None, keys::BOOT_IMAGE, V::Text(IMAGE.into())), &Name::new("setting.set"));
    }

    /// What the stand-in was asked of GCE's compute interface (the issuer's token requests apart).
    pub fn compute_requests(&self) -> Vec<String> {
        self.service.seen().iter().filter(|seen| seen.path.starts_with("/compute/")).map(|seen| format!("{} {}", seen.method, seen.path)).collect()
    }
}
