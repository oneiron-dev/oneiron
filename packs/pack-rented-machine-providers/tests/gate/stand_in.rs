//! Loopback compute and OAuth endpoints. All credentials are synthetic.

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

pub fn a_key(what: &str) -> Id {
    Id::of(TEST, &[what.as_bytes()])
}

const WHEN: &str = "1970-01-01T00:00:00.000+00:00";

#[derive(Default)]
pub struct Gce {
    pub instances: BTreeMap<String, Value>,
    pub deletes: usize,
    operations: BTreeMap<String, Value>,
    issued: u32,
}

impl Gce {
    pub fn holds(&mut self, name: &str, labels: Value) {
        let zone = format!("https://www.googleapis.com/compute/v1/projects/{PROJECT}/zones/{ZONE}");
        self.instances.insert(name.into(), json!({
            "kind":"compute#instance", "id":"987654321", "name":name, "zone":zone,
            "machineType":format!("{zone}/machineTypes/g2-standard-8"), "status":"RUNNING", "labels":labels
        }));
    }

    pub fn holds_ours(&mut self, key: &Id) {
        let labels = json!({
            wire::VAULT_LABEL: wire::account_tag(&home().world, &Vault::account()),
            wire::KEY_LABEL: wire::key_label(key),
            wire::RATE_LABEL: "3"
        });
        self.holds(&wire::box_name(key), labels);
        self.completed(wire::request_id(&[b"insert", key.as_bytes()]));
    }

    pub fn stops(&mut self, name: &str) {
        let instance = self.instances.get_mut(name).unwrap();
        instance["status"] = json!("TERMINATED");
        instance["lastStopTimestamp"] = json!(WHEN);
    }

    fn completed(&mut self, id: String) {
        let op = json!({
            "kind":"compute#operation", "clientOperationId":id,
            "insertTime":WHEN, "endTime":WHEN, "status":"DONE",
        });
        self.operations.insert(id, op);
    }

    fn listing(&self, seen: &Seen) -> Answer {
        let filter = query(seen, "filter").unwrap();
        let wanted = filter.split('"').nth(1).unwrap();
        let label = filter.strip_prefix("labels.").and_then(|rest| rest.split_whitespace().next());
        let rows = self.instances.values().filter(|v| {
            let field = label.map_or(&v["name"], |key| &v["labels"][key]);
            field == wanted
        });
        let (kind, values) = if seen.path.contains("/aggregated/operations") {
            ("operations", self.operations.get(wanted).into_iter().collect::<Vec<_>>())
        } else {
            assert!(seen.path.contains("/aggregated/instances"));
            ("instances", rows.collect())
        };
        let entry = if values.is_empty() {
            json!({"warning":{"code":"NO_RESULTS_ON_PAGE"}})
        } else {
            json!({(kind): values})
        };
        Answer::new(200, json!({"items":{format!("zones/{ZONE}"):entry}}).to_string())
    }

    fn request(&mut self, seen: &Seen) -> Answer {
        if !seen.header("authorization").is_some_and(|v| v.starts_with(&format!("Bearer {SHORT_LIVED}"))) {
            return error(401, "authError");
        }
        let path = seen.path.split('?').next().unwrap();
        let project = format!("/compute/v1/projects/{PROJECT}/");
        let Some(relative) = path.strip_prefix(&project) else { return error(404, "notFound") };
        if relative.starts_with("aggregated/") {
            assert_eq!(seen.method, "GET");
            return self.listing(seen);
        }
        // None of these Gate scenarios has a hold for creating a new instance.
        if seen.method == "POST" {
            return error(403, "quotaExceeded");
        }
        let Some(name) = relative.strip_prefix(&format!("zones/{ZONE}/instances/")) else {
            return error(404, "notFound");
        };
        if seen.method == "GET" {
            return match self.instances.get(name) {
                Some(instance) => Answer::new(200, instance.to_string()),
                None => error(404, "notFound"),
            };
        }
        assert_eq!(seen.method, "DELETE");
        self.deletes += 1;
        let id = query(seen, "requestId").unwrap();
        if let Some(op) = self.operations.get(&id) {
            return Answer::new(200, op.to_string());
        }
        if self.instances.remove(name).is_none() {
            return error(404, "notFound");
        }
        self.completed(id.clone());
        let op = json!({"kind":"compute#operation", "clientOperationId":id, "status":"RUNNING"});
        Answer::new(200, op.to_string())
    }
}

fn error(status: u16, reason: &str) -> Answer {
    let body = json!({"error":{"code":status, "errors":[{"domain":"global", "reason":reason}]}});
    Answer::new(status, body.to_string())
}

fn query(seen: &Seen, name: &str) -> Option<String> {
    let query = seen.path.split_once('?')?.1;
    let (_, value) = query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name)?;
    Some(value.replace("%20", " ").replace("%22", "\"").replace("%3D", "=").replace('+', " "))
}

fn routes(far: &Arc<Mutex<Gce>>) -> Vec<Route> {
    ["POST", "GET", "DELETE"].into_iter().map(|method| {
        let far = Arc::clone(far);
        Route::new(method, "/compute/v1/projects/*", move |seen| far.lock().unwrap().request(seen))
    }).collect()
}

/// The issuer: a token endpoint of its own, on a service of its own (the login's value goes there alone).
fn issuer_routes(far: &Arc<Mutex<Gce>>) -> Vec<Route> {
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
    pub fn installed() -> Vault {
        let gpu = crate::calling_pack::CallingBody::new(pack_rented_machine_providers::gce::PACK);
        Vault::installed_beside(gpu.declaration.clone(), gpu)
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

    pub fn connect(&mut self) {
        let project = PROJECT;
        let account = account_id(project);
        let purposes = [verbs::UP, verbs::DOWN, verbs::LOOK_UP, verbs::BOX_LIST, verbs::BOX_SWEEP].into_iter();
        let bindings = purposes.map(|purpose| Binding { account, destination: Destination { host: HOST.into(), subdomains: false }, purpose }).collect();
        let issuer = Destination { host: ISSUER.into(), subdomains: false };
        let client: PutDone = self.owner(Name::new("secret.put"), &PutArgs { bindings: Vec::new(), placement: Placement::ClientSecret { issuer: issuer.clone() }, paid: false, value: CLIENT_SECRET.to_vec() }, core_vault::log::log_place());
        let client = RenewalClient::Confidential { id: CLIENT_ID.into(), secret: Handle(client.secret) };
        let placement = Placement::BearerRenewedByClient { issuer, path: "/token".into(), client };
        let kept: PutDone = self.owner(Name::new("secret.put"), &PutArgs { bindings, placement, paid: false, value: REFRESH.to_vec() }, core_vault::log::log_place());
        let args = ConnectArgs { project: project.into(), login: kept.secret.0 };
        let connected: AccountSeen = self.owner(verbs::ACCOUNT_CONNECT, &args, home());
        assert_eq!((connected.account, connected.project.as_str()), (account, project));
    }

    pub fn offer(&mut self) {
        use core_pack_api::decls::setting::Value as V;
        let fields: BTreeMap<String, V> = [
            ("rate", V::Int(3)),
            ("disk_rate", V::Int(1)),
            ("zone", V::Text(ZONE.into())),
            ("spot", V::Bool(true)),
            ("ends", V::Bool(true)),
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
