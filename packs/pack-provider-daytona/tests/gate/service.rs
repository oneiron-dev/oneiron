//! Daytona on loopback ports, one for each of its hosts: two organizations, each with its own key. What was made
//! stands between calls, time stops and deletes an idle box, one fault at a time is laid on a request, and what it
//! TOOK is counted apart from what it was asked. Its prices are written here again and are not the pack's.

use core_pack_api::rows::scope::Moment;
use forms_compute::kit::moment;
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub const ORG_A: &str = "org-a";
pub const ORG_B: &str = "org-b";

/// The key of an organization. No such key exists.
pub fn key_of(organization: &str) -> String {
    match organization {
        ORG_A => "stand-in-key-0001".into(),
        _ => "stand-in-key-0002".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum On {
    Key,
    Limits,
    List,
    OneBox,
    Create,
    Stop,
    Delete,
    Spent,
    Toolbox,
}

/// One fault, laid on the next request about one thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Answers this status, and takes nothing.
    Status(u16),
    /// Takes the request, and then answers this status.
    TakenThen(u16),
    /// Closes the connection with no answer, and takes nothing.
    Dropped,
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Answers 200 with this.
    Says(Value),
}

/// One organization: what its key may do, what it has and what it used.
pub struct Organization {
    pub permissions: Vec<&'static str>,
    pub limits: Value,
    pub boxes: BTreeMap<String, Value>,
    /// What ended boxes cost, in millionths of a dollar: (id, from, to, amount).
    pub spent: Vec<(String, u64, u64, u64)>,
    /// It does not delete a box at its stop, whatever the box was made with.
    pub keeps_stopped: bool,
    /// Its charges say that they are final.
    pub certifies: bool,
    pub creates: usize,
    pub ends: usize,
}

impl Default for Organization {
    fn default() -> Self {
        Organization {
            permissions: vec!["write:sandboxes", "delete:sandboxes", "read:limits"],
            limits: json!({
                "regionUsage": [{
                    "regionId": "us", "sandboxClass": "small",
                    "totalCpuQuota": 100, "currentCpuUsage": 16,
                    "totalMemoryQuota": 200, "currentMemoryUsage": 32,
                    "totalDiskQuota": 300, "currentDiskUsage": 40,
                    "maxCpuPerSandbox": 4, "maxMemoryPerSandbox": 8, "maxDiskPerSandbox": 10,
                }],
                "currentSnapshotUsage": 3, "totalSnapshotQuota": 100,
            }),
            boxes: BTreeMap::new(),
            spent: Vec::new(),
            keeps_stopped: false,
            certifies: false,
            creates: 0,
            ends: 0,
        }
    }
}

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

fn whole(one: &Value, field: &str) -> u64 {
    one[field].as_u64().unwrap_or(0)
}

/// What a box cost until `to`: its whole rate while it ran, and its disk above 5 GiB alone once it was stopped.
fn cost(one: &Value, to: u64) -> u64 {
    let disk = 108 * whole(one, "disk").saturating_sub(5);
    let running = 50_400 * whole(one, "cpu") + 16_200 * whole(one, "memory") + disk;
    let stopped = one["_stopped"].as_u64().unwrap_or(to).min(to);
    (running * (stopped - whole(one, "_made")) + disk * (to - stopped)).div_ceil(HOUR)
}

impl Organization {
    fn end(&mut self, id: &str, at: u64) {
        if let Some(one) = self.boxes.remove(id) {
            let spent = (id.into(), whole(&one, "_made"), at, cost(&one, at));
            self.spent.push(spent);
        }
    }

    /// An idle box is stopped, and one that deletes at its stop is gone then.
    fn pass_time(&mut self, now: u64) {
        let over = |one: &Value| {
            let idle = one["autoStopInterval"].as_u64().unwrap_or(0) * MINUTE;
            let at = whole(one, "_touched") + idle;
            (one["state"] == "started" && idle > 0 && at <= now).then_some(at)
        };
        let ids: Vec<(String, u64)> = (self.boxes.iter())
            .filter_map(|(id, one)| over(one).map(|at| (id.clone(), at)))
            .collect();
        for (id, at) in ids {
            match self.boxes.get_mut(&id).filter(|_| self.keeps_stopped) {
                Some(one) => (one["state"], one["_stopped"]) = (json!("stopped"), json!(at)),
                None => self.end(&id, at),
            }
        }
    }

    fn named(&self, one: &str) -> Option<&Value> {
        let called = |seen: &&Value| seen["name"] == one;
        self.boxes
            .get(one)
            .or_else(|| self.boxes.values().find(called))
    }

    fn create(&mut self, asked: &Value, made: usize, now: u64) -> Answer {
        if self.named(asked["name"].as_str().unwrap()).is_some() {
            return Answer::new(409, r#"{"statusCode":409,"message":"name taken"}"#);
        }
        let id = format!("sbx-{made:04}");
        let mut one = asked.clone();
        one["id"] = json!(id);
        one["state"] = json!("started");
        one["createdAt"] = json!(moment::write(Moment(now)));
        one["lastActivityAt"] = one["createdAt"].clone();
        (one["_made"], one["_touched"]) = (json!(now), json!(now));
        self.boxes.insert(id, one.clone());
        self.creates += 1;
        Answer::new(200, one.to_string())
    }

    fn spent(&self, now: u64) -> Value {
        let standing = self.boxes.iter();
        let standing =
            standing.map(|(id, one)| (id.clone(), whole(one, "_made"), now, cost(one, now)));
        let rows = self.spent.iter().cloned().chain(standing);
        let row = |(id, from, to, amount): (String, u64, u64, u64)| {
            let price = format!("{}.{:06}", amount / 1_000_000, amount % 1_000_000);
            let mut row = json!({
                "sandboxId": id,
                "firstStart": moment::write(Moment(from)),
                "lastEnd": moment::write(Moment(to)),
                "totalPrice": serde_json::from_str::<Value>(&price).unwrap(),
            });
            if self.certifies {
                row["final"] = json!(true);
            }
            row
        };
        rows.map(row).collect()
    }
}

#[derive(Default)]
pub struct Far {
    /// The service's clock, which the test moves beside the vault's.
    pub now: u64,
    pub organizations: BTreeMap<&'static str, Organization>,
    faults: VecDeque<(On, Fault)>,
    made: usize,
}

impl Far {
    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    pub fn of(&mut self, organization: &str) -> &mut Organization {
        self.organizations.get_mut(organization).unwrap()
    }

    fn answer(&mut self, on: On, seen: &Seen) -> Answer {
        let now = self.now;
        let bearer = seen.header("Authorization").unwrap_or_default();
        let whose = |name: &&&str| bearer == format!("Bearer {}", key_of(name));
        let Some(name) = self.organizations.keys().find(whose).copied() else {
            return Answer::new(401, "");
        };
        let at = self.faults.iter().position(|(about, _)| *about == on);
        let fault = at.and_then(|at| self.faults.remove(at)).map(|(_, f)| f);
        match &fault {
            Some(Fault::Status(status)) => return Answer::new(*status, "{}"),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            Some(Fault::Says(value)) => return Answer::new(200, value.to_string()),
            _ => {}
        }
        for one in self.organizations.values_mut() {
            one.pass_time(now);
        }
        let parts: Vec<&str> = path(seen).split('/').skip(1).collect();
        let organization = self.organizations.get_mut(name).unwrap();
        // A path that names another organization than the key's is not answered.
        let named = parts
            .iter()
            .position(|part| part.starts_with("organization"));
        if named.is_some_and(|at| parts[at + 1] != name) {
            return Answer::new(403, "");
        }
        let id = parts.get(2).copied().unwrap_or_default();
        let said = match on {
            On::Key => Answer::new(
                200,
                json!({ "name": "the tests", "organizationId": name,
                    "permissions": organization.permissions })
                .to_string(),
            ),
            On::Limits => Answer::new(200, organization.limits.to_string()),
            On::List => {
                let items: Vec<&Value> = organization.boxes.values().collect();
                Answer::new(200, json!({ "items": items }).to_string())
            }
            On::OneBox => match organization.named(id) {
                Some(one) => Answer::new(200, one.to_string()),
                None => Answer::new(404, "{}"),
            },
            On::Spent => Answer::new(200, organization.spent(now).to_string()),
            On::Create => {
                let asked = serde_json::from_slice(&seen.body).unwrap();
                self.made += 1;
                organization.create(&asked, self.made, now)
            }
            On::Stop | On::Delete if organization.boxes.contains_key(id) => {
                organization.end(id, now);
                organization.ends += 1;
                Answer::new(200, "{}")
            }
            On::Stop | On::Delete | On::Toolbox => Answer::new(404, "{}"),
        };
        match fault {
            Some(Fault::ReplyLost) => Answer::as_written(vec![]),
            Some(Fault::TakenThen(status)) => Answer::new(status, "{}"),
            _ => said,
        }
    }
}

fn path(seen: &Seen) -> &str {
    seen.path.split('?').next().unwrap()
}

fn about(seen: &Seen) -> Option<On> {
    let parts: Vec<&str> = path(seen).split('/').skip(1).collect();
    Some(match (seen.method.as_str(), parts.as_slice()) {
        ("GET", ["api", "api-keys", "current"]) => On::Key,
        ("GET", ["api", "organizations", _, "usage"]) => On::Limits,
        ("GET", ["api", "sandbox"]) => On::List,
        ("GET", ["api", "sandbox", _]) => On::OneBox,
        ("POST", ["api", "sandbox"]) => On::Create,
        ("POST", ["api", "sandbox", _, "stop"]) => On::Stop,
        ("DELETE", ["api", "sandbox", _]) => On::Delete,
        ("GET", ["organization", _, "usage", "sandbox"]) => On::Spent,
        (_, ["toolbox", ..]) => On::Toolbox,
        _ => return None,
    })
}

pub struct Daytona {
    pub api: Service,
    pub proxy: Service,
    pub analytics: Service,
    far: Arc<Mutex<Far>>,
}

impl Daytona {
    pub fn start() -> Daytona {
        let organizations = [ORG_A, ORG_B].map(|name| (name, Organization::default()));
        let far = Arc::new(Mutex::new(Far {
            organizations: organizations.into(),
            ..Far::default()
        }));
        let host = |takes: fn(On) -> bool| {
            let route = |method: &str| {
                let far = far.clone();
                Route::new(method, "/*", move |seen: &Seen| {
                    let on = about(seen).filter(|on| takes(*on));
                    let mut far = far.lock().unwrap();
                    on.map_or_else(|| Answer::new(404, ""), |on| far.answer(on, seen))
                })
            };
            Service::start(["GET", "POST", "DELETE"].map(route).into())
        };
        Daytona {
            api: host(|on| !matches!(on, On::Spent | On::Toolbox)),
            proxy: host(|on| on == On::Toolbox),
            analytics: host(|on| on == On::Spent),
            far,
        }
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// Every request that arrived, at any host.
    pub fn seen(&self) -> Vec<Seen> {
        let hosts = [&self.api, &self.proxy, &self.analytics];
        hosts.iter().flat_map(|host| host.seen()).collect()
    }

    /// How many requests about this thing arrived, taken or not.
    pub fn asked(&self, on: On) -> usize {
        let seen = self.seen();
        seen.iter().filter(|seen| about(seen) == Some(on)).count()
    }
}
