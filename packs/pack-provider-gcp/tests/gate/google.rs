//! Google on loopback ports: Compute Engine, Cloud Billing and Pub/Sub for two projects, and the issuer of short-lived
//! logins over TLS. What was made stands between calls, and one fault at a time is laid on it.

use core_pack_api::rows::scope::Moment;
use forms_compute::kit::{label, moment};
use pack_provider_gcp::wire::Budget;
use proofs_outside_service::{Answer, Authority, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub const ISSUER: &str = "oauth2.googleapis.com";
pub const PROJECTS: [&str; 2] = ["example-project-1", "example-project-2"];
pub const ACCOUNTS: [&str; 2] = ["billingAccounts/acct-0001", "billingAccounts/acct-0002"];
/// Made-up logins: no such client and no such key exists.
pub const CLIENT_ID: &str = "stand-in-client-0001.apps.example.invalid";
pub const CLIENT_SECRET: &str = "stand-in-client-secret-0001";

pub fn refresh(account: usize) -> String {
    format!("stand-in-refresh-{}", PROJECTS[account])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Create,
    End,
    Find,
    Operations,
    Machines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answers this status with this reason, and takes nothing.
    Error(u16, &'static str),
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Closes the connection, and takes nothing.
    Dropped,
    /// A zone did not answer: nothing of it is shown.
    Partial,
    /// Takes the create, and the operation ends in this error.
    Fails(&'static str),
}

#[derive(Default)]
pub struct Project {
    pub billing_account: String,
    pub billing_on: bool,
    pub machines: BTreeMap<String, Value>,
    pub disks: BTreeMap<String, Value>,
    pub operations: Vec<Value>,
    /// The messages of the one subscription that nobody acknowledged.
    pub messages: Vec<Value>,
    pub acknowledged: Vec<String>,
}

#[derive(Default)]
pub struct Far {
    /// Google's clock, which the test moves beside the vault's.
    pub now: u64,
    pub projects: BTreeMap<String, Project>,
    /// How many things one page of a listing holds.
    pub page: usize,
    pub renewed: usize,
    /// What was made is not shown yet: every listing and every read leaves it out.
    pub hidden: bool,
    faults: VecDeque<(On, Fault)>,
    numbers: u64,
}

fn written(at: u64) -> String {
    moment::write(Moment(at)).unwrap()
}

impl Far {
    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    fn fault(&mut self, on: On) -> Option<Fault> {
        let at = self.faults.iter().position(|(about, _)| *about == on)?;
        self.faults.remove(at).map(|(_, fault)| fault)
    }

    pub fn first(&mut self) -> &mut Project {
        self.projects.get_mut(PROJECTS[0]).unwrap()
    }

    /// A budget tells its month so far.
    pub fn publish(&mut self, project: &str, said: &Value, billing_account: &str) {
        let data = base64(said.to_string().as_bytes());
        self.publish_raw(project, &data, billing_account);
    }

    /// A message of any words; one of no account says none.
    pub fn publish_raw(&mut self, project: &str, data: &str, account: &str) {
        self.numbers += 1;
        let ack = format!("ack-{}", self.numbers);
        let number = account.trim_start_matches("billingAccounts/");
        let mut message = json!({ "ackId": ack, "message": {
            "data": data, "messageId": self.numbers.to_string(), "publishTime": written(self.now),
            "attributes": { "billingAccountId": number, "schemaVersion": "1.0" },
        }});
        if number.is_empty() {
            message["message"]["attributes"] = json!({});
        }
        let project = self.projects.get_mut(project).unwrap();
        project.messages.push(message);
    }

    /// Google ends a machine by itself.
    pub fn ends(&mut self, project: &str, name: &str, kind: &str, at: u64) {
        let machine = self.projects[project].machines[name].clone();
        self.operation(project, kind, "", &machine, at, None);
        let project = self.projects.get_mut(project).unwrap();
        project.machines.remove(name);
        project.disks.remove(name);
    }

    /// The machines whose `maxRunDuration` is over are deleted, and each disk made to go with its machine.
    fn pass_time(&mut self) {
        let mut over = Vec::new();
        for (project, held) in &self.projects {
            for (name, one) in &held.machines {
                let at = one["ends_at"].as_u64().unwrap();
                if at <= self.now {
                    over.push((project.clone(), name.clone(), at));
                }
            }
        }
        for (project, name, at) in over {
            self.ends(
                &project,
                &name,
                "compute.instances.deleteOnMaxRunDuration",
                at,
            );
        }
    }

    fn operation(
        &mut self,
        project: &str,
        kind: &str,
        request: &str,
        machine: &Value,
        at: u64,
        fails: Option<&str>,
    ) -> Value {
        let mut done = json!({
            "kind": "compute#operation", "id": format!("7{}", self.numbers), "operationType": kind,
            "clientOperationId": request, "status": "DONE", "targetId": machine["id"],
            "targetLink": machine["selfLink"], "insertTime": written(at), "endTime": written(at),
        });
        if let Some(code) = fails {
            done["error"] = json!({ "errors": [{ "code": code, "message": "it failed" }] });
        }
        let held = self.projects.get_mut(project).unwrap();
        held.operations.push(done.clone());
        // The answer of a change comes before the change is done.
        done["status"] = json!(if fails.is_some() { "DONE" } else { "RUNNING" });
        done
    }

    fn create(&mut self, project: &str, zone: &str, seen: &Seen, fault: Option<Fault>) -> Answer {
        let asked: Value = serde_json::from_slice(&seen.body).unwrap();
        let (name, request) = (text(&asked, "name"), query(seen, "requestId"));
        let held = &self.projects[project];
        if let Some(same) = held
            .operations
            .iter()
            .find(|op| op["clientOperationId"] == *request)
        {
            return Answer::new(200, same.to_string());
        }
        if held.machines.contains_key(&name) {
            return error(409, "alreadyExists");
        }
        self.numbers += 1;
        let link = format!("https://www.googleapis.com/compute/v1/projects/{project}/zones/{zone}");
        let (number, now) = (format!("90{}", self.numbers), written(self.now));
        let run: u64 = text(&asked["scheduling"]["maxRunDuration"], "seconds")
            .parse()
            .unwrap();
        let machine = json!({
            "kind": "compute#instance", "id": number, "name": name, "zone": link,
            "selfLink": format!("{link}/instances/{name}"), "status": "RUNNING",
            "machineType": format!("{link}/{}", asked["machineType"].as_str().unwrap().rsplit_once("zones/").unwrap().1.split_once('/').unwrap().1),
            "labels": asked["labels"], "creationTimestamp": now, "lastStartTimestamp": now,
            "networkInterfaces": [{ "accessConfigs": [{ "natIP": "192.0.2.7" }] }],
            "ends_at": self.now + run * 1_000,
        });
        if let Some(Fault::Fails(code)) = fault {
            let kind = "compute.instances.insert";
            let op = self.operation(project, kind, &request, &machine, self.now, Some(code));
            return Answer::new(200, op.to_string());
        }
        let params = &asked["disks"][0]["initializeParams"];
        let disk = json!({
            "kind": "compute#disk", "id": format!("80{}", self.numbers), "name": name, "zone": link,
            "status": "READY", "sizeGb": params["diskSizeGb"], "labels": params["labels"],
            "creationTimestamp": now, "users": [machine["selfLink"]],
        });
        let kind = "compute.instances.insert";
        let op = self.operation(project, kind, &request, &machine, self.now, None);
        let held = self.projects.get_mut(project).unwrap();
        held.machines.insert(name.clone(), machine);
        held.disks.insert(name, disk);
        Answer::new(200, op.to_string())
    }

    fn end(&mut self, project: &str, rest: &[&str], seen: &Seen) -> Answer {
        let (request, now) = (query(seen, "requestId"), self.now);
        let held = &self.projects[project];
        if let Some(same) = held
            .operations
            .iter()
            .find(|op| op["clientOperationId"] == *request)
        {
            return Answer::new(200, same.to_string());
        }
        let (name, kind) = match rest {
            ["instances", name, "stop"] => (*name, "stop"),
            ["instances", name] => (*name, "delete"),
            ["disks", name] => (*name, "compute.disks.delete"),
            _ => return error(404, "notFound"),
        };
        let what = if rest[0] == "disks" {
            &held.disks
        } else {
            &held.machines
        };
        let Some(one) = what.get(name).cloned() else {
            return error(404, "notFound");
        };
        let op = self.operation(project, kind, &request, &one, now, None);
        let held = self.projects.get_mut(project).unwrap();
        match kind {
            "stop" => {
                let one = held.machines.get_mut(name).unwrap();
                one["status"] = json!("TERMINATED");
                one["lastStopTimestamp"] = json!(written(now));
            }
            "delete" => {
                held.machines.remove(name);
                held.disks.remove(name);
            }
            _ => drop(held.disks.remove(name)),
        }
        Answer::new(200, op.to_string())
    }

    /// A listing over every zone, a page at a time, by the one filter it was asked with.
    fn listing(&self, project: &str, what: &str, seen: &Seen, fault: Option<Fault>) -> Answer {
        let held = &self.projects[project];
        let all: Vec<&Value> = match what {
            "instances" => held.machines.values().collect(),
            "disks" => held.disks.values().collect(),
            _ => held.operations.iter().collect(),
        };
        let filter = query(seen, "filter");
        // One comparison, or several that must all hold, each in its own brackets. A field may be a label's.
        let clauses: Vec<&str> = (filter.trim_matches(['(', ')']).split(") ("))
            .filter(|clause| !clause.is_empty())
            .collect();
        let holds = |one: &Value, clause: &str| {
            let (field, wanted) = clause.split_once(" = ").unwrap();
            let pointer = format!("/{}", field.replace('.', "/"));
            one.pointer(&pointer) == Some(&json!(wanted.trim_matches('"')))
        };
        let fits = |one: &&Value| !self.hidden && clauses.iter().all(|clause| holds(one, clause));
        let found: Vec<&Value> = all.into_iter().filter(fits).collect();
        let from: usize = query(seen, "pageToken").parse().unwrap_or(0);
        let to = (from + self.page).min(found.len());
        let mut zones =
            json!({ "zones/us-central1-b": { "warning": { "code": "NO_RESULTS_ON_PAGE" } } });
        let partial = fault == Some(Fault::Partial);
        zones["zones/us-central1-a"] = match partial {
            true => json!({ "warning": { "code": "UNREACHABLE" } }),
            false => json!({ (what): &found[from.min(to)..to] }),
        };
        let mut page = json!({ "kind": "compute#aggregatedList", "items": zones });
        if partial {
            page["unreachables"] = json!(["zones/us-central1-a"]);
        }
        if to < found.len() {
            page["nextPageToken"] = json!(to.to_string());
        }
        Answer::new(200, page.to_string())
    }

    fn compute(&mut self, seen: &Seen) -> Answer {
        let parts: Vec<&str> = path(seen).split('/').skip(4).collect();
        let (project, rest) = (parts[0], &parts[1..]);
        let on = match (seen.method.as_str(), rest) {
            ("GET", ["aggregated", "operations"]) => On::Operations,
            ("GET", ["aggregated", "instances"]) if query(seen, "filter").is_empty() => {
                On::Machines
            }
            ("GET", _) => On::Find,
            ("POST", ["zones", _, "instances"]) => On::Create,
            _ => On::End,
        };
        let fault = self.fault(on);
        match fault {
            Some(Fault::Error(status, reason)) => return error(status, reason),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            _ => {}
        }
        let said = match rest {
            ["aggregated", what] => self.listing(project, what, seen, fault),
            ["zones", zone, "instances"] => self.create(project, zone, seen, fault),
            ["zones", _, what, name] if seen.method == "GET" => {
                let held = &self.projects[project];
                let what = if *what == "disks" {
                    &held.disks
                } else {
                    &held.machines
                };
                match what.get(*name).filter(|_| !self.hidden) {
                    Some(one) => Answer::new(200, one.to_string()),
                    None => error(404, "notFound"),
                }
            }
            ["zones", _, rest @ ..] => self.end(project, rest, seen),
            _ => error(404, "notFound"),
        };
        match fault {
            Some(Fault::ReplyLost) => Answer::as_written(vec![]),
            _ => said,
        }
    }

    /// `/v1/projects/<project>/...` of Cloud Billing and of Pub/Sub.
    fn others(&mut self, seen: &Seen) -> Answer {
        let parts: Vec<&str> = path(seen).split('/').skip(3).collect();
        let held = self.projects.get_mut(parts[0]).unwrap();
        match (seen.method.as_str(), &parts[1..]) {
            ("GET", ["billingInfo"]) => {
                let mut said = json!({
                    "name": format!("projects/{}/billingInfo", parts[0]), "projectId": parts[0],
                    "billingAccountName": held.billing_account,
                });
                // A field that is false is left out.
                if held.billing_on {
                    said["billingEnabled"] = json!(true);
                }
                Answer::new(200, said.to_string())
            }
            ("POST", ["subscriptions", asked]) => {
                let (subscription, act) = asked.split_once(':').unwrap();
                assert_eq!(subscription, "oneiron-budgets");
                let queue = &mut held.messages;
                let asked: Value = serde_json::from_slice(&seen.body).unwrap();
                if act == "pull" {
                    let said = match queue.is_empty() {
                        true => json!({}),
                        false => json!({ "receivedMessages": queue }),
                    };
                    return Answer::new(200, said.to_string());
                }
                for id in asked["ackIds"].as_array().unwrap() {
                    queue.retain(|one| one["ackId"] != *id);
                    held.acknowledged.push(id.as_str().unwrap().to_owned());
                }
                Answer::new(200, "{}")
            }
            _ => error(404, "notFound"),
        }
    }

    fn answer(&mut self, seen: &Seen) -> Answer {
        self.pass_time();
        let compute = seen.path.starts_with("/compute/");
        let project = path(seen)
            .split('/')
            .nth(if compute { 4 } else { 3 })
            .unwrap();
        let login = seen.header("authorization").unwrap_or_default();
        if !login.starts_with("Bearer stand-in-access-") {
            return error(401, "authError");
        }
        // Each login is good in its own project.
        if !login.contains(project) {
            return error(403, "forbidden");
        }
        if compute {
            self.compute(seen)
        } else {
            self.others(seen)
        }
    }
}

fn error(status: u16, reason: &str) -> Answer {
    let errors = json!([{ "domain": "global", "reason": reason }]);
    let said = json!({ "error": { "code": status, "errors": errors } });
    Answer::new(status, said.to_string())
}

pub fn text(value: &Value, field: &str) -> String {
    value[field].as_str().unwrap_or_default().to_owned()
}

pub fn path_of(seen: &Seen) -> &str {
    path(seen)
}

fn path(seen: &Seen) -> &str {
    seen.path.split('?').next().unwrap()
}

/// A value of the query, as the far side reads it.
pub fn query(seen: &Seen, name: &str) -> String {
    let pairs = seen.path.split_once('?').map_or("", |(_, pairs)| pairs);
    let mut values = pairs.split('&').filter_map(|pair| pair.split_once('='));
    let Some((_, value)) = values.find(|(called, _)| *called == name) else {
        return String::new();
    };
    let (mut out, mut rest) = (Vec::new(), value.as_bytes());
    while let Some((&first, more)) = rest.split_first() {
        rest = more;
        if first == b'%' {
            let hex = std::str::from_utf8(&more[..2]).unwrap();
            out.push(u8::from_str_radix(hex, 16).unwrap());
            rest = &more[2..];
        } else {
            out.push(if first == b'+' { b' ' } else { first });
        }
    }
    String::from_utf8(out).unwrap()
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let held = three
            .iter()
            .fold(0u32, |held, b| (held << 8) | u32::from(*b))
            << (8 * (3 - three.len()));
        for at in 0..4 {
            let digit = DIGITS[(held >> (18 - 6 * at)) as usize & 63];
            out.push(if at <= three.len() {
                char::from(digit)
            } else {
                '='
            });
        }
    }
    out
}

/// What a budget's message says, in Google's own fields.
pub fn costs(budget: Budget, currency: &str, cost: &str, amount: &str) -> Value {
    let said = format!(
        r#"{{"budgetDisplayName":"{}","costAmount":{cost},"costIntervalStart":"2027-01-01T08:00:00Z","budgetAmount":{amount},"budgetAmountType":"SPECIFIED_AMOUNT","currencyCode":"{currency}"}}"#,
        budget.name()
    );
    serde_json::from_str(&said).unwrap()
}

pub struct Google {
    pub service: Service,
    /// The issuer of short-lived logins, over TLS.
    pub issuer: Service,
    pub authority: Authority,
    far: Arc<Mutex<Far>>,
    /// How many requests the vault's own making sent.
    pub before: usize,
}

impl Google {
    pub fn start() -> Google {
        let mut far = Far {
            page: 100,
            ..Far::default()
        };
        for (project, account) in PROJECTS.iter().zip(ACCOUNTS) {
            let held = Project {
                billing_account: account.into(),
                billing_on: true,
                ..Project::default()
            };
            far.projects.insert(project.to_string(), held);
        }
        let far = Arc::new(Mutex::new(far));
        let route = |method: &str| {
            let far = Arc::clone(&far);
            Route::new(method, "/*", move |seen| far.lock().unwrap().answer(seen))
        };
        let service = Service::start(["GET", "POST", "DELETE", "PUT", "PATCH"].map(route).into());
        let renewed = Arc::clone(&far);
        let token = Route::new("POST", "/token", move |seen| token(&renewed, seen));
        let authority = Authority::new();
        let issuer = Service::start_over_tls(vec![token], authority.certificate_for(ISSUER));
        Google {
            service,
            issuer,
            authority,
            far,
            before: 0,
        }
    }

    /// The requests since the vault was made.
    pub fn since(&self) -> Vec<Seen> {
        self.service.seen().split_off(self.before)
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// The requests so far that hold this text in their method and path.
    pub fn asked(&self, what: &str) -> usize {
        let line = |seen: &Seen| format!("{} {}", seen.method, seen.path);
        let seen = self.since();
        seen.iter().filter(|seen| line(seen).contains(what)).count()
    }

    pub fn creates(&self) -> Vec<Seen> {
        let create = |seen: &Seen| seen.method == "POST" && path(seen).ends_with("/instances");
        self.service.seen().into_iter().filter(create).collect()
    }
}

/// Google's token endpoint: a form with exactly these fields for a refresh by a confidential client.
fn token(far: &Mutex<Far>, seen: &Seen) -> Answer {
    let body = String::from_utf8_lossy(&seen.body).into_owned();
    let fields: BTreeMap<&str, &str> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    let client = fields.get("client_id") == Some(&CLIENT_ID)
        && fields.get("client_secret") == Some(&CLIENT_SECRET)
        && fields.get("grant_type") == Some(&"refresh_token");
    let whose = fields
        .get("refresh_token")
        .and_then(|login| login.strip_prefix("stand-in-refresh-"));
    let Some(project) = whose.filter(|_| client) else {
        return Answer::new(400, r#"{"error":"invalid_grant"}"#);
    };
    let mut far = far.lock().unwrap();
    far.renewed += 1;
    let access = format!("stand-in-access-{project}-{}", far.renewed);
    let said = json!({ "access_token": access, "expires_in": 3599, "token_type": "Bearer" });
    Answer::new(200, said.to_string())
}

/// The labels of what somebody else made.
pub fn theirs() -> Value {
    json!({ label::VAULT: "vanother", label::LEASE: "lanother" })
}
