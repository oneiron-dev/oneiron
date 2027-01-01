//! Agent37 on loopback ports: its two hosts for two workspaces, each reading the key from its own header. What was made
//! stands between calls, sleeps and is deleted by the clock, and one fault at a time is laid on it.

use core_pack_api::rows::scope::Moment;
use forms_compute::kit::moment;
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub const WORKSPACES: [&str; 2] = ["ws-a", "ws-b"];
/// Made-up keys: no such key exists. A workspace has one key, which goes to both hosts.
pub const KEYS: [&str; 2] = ["stand-in-key-0001", "stand-in-key-0002"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Create,
    End,
    List,
    Wallet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answers this status with this code, and takes nothing.
    Error(u16, &'static str),
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Closes the connection, and takes nothing.
    Dropped,
    /// Says that more follow.
    More,
}

pub struct Workspace {
    pub billing: Value,
    pub instances: BTreeMap<String, Value>,
}

pub struct Far {
    /// Agent37's clock, which the test moves beside the vault's.
    pub now: u64,
    pub held: [Workspace; 2],
    /// Whether the lists show the labels they were given.
    pub shows_labels: bool,
    /// What was made is not shown yet: the list leaves it out.
    pub hidden: bool,
    /// Commands that were run, and requests to either host that a key did not open.
    pub commands: usize,
    pub refused: usize,
    /// Creates that were taken, whatever was answered.
    pub made: usize,
    faults: VecDeque<(On, Fault)>,
}

pub fn clean_wallet() -> Value {
    json!({
        "balance_usd": 41.87, "tier": 2, "memory_limit_gb": 200, "past_due": false,
        "auto_top_up": { "enabled": false },
    })
}

fn error(status: u16, code: &str) -> Answer {
    let said = json!({ "error": { "code": code, "message": "it was refused" } });
    Answer::new(status, said.to_string())
}

impl Far {
    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    fn fault(&mut self, on: On) -> Option<Fault> {
        let at = self.faults.iter().position(|(about, _)| *about == on)?;
        self.faults.remove(at).map(|(_, fault)| fault)
    }

    pub fn first(&mut self) -> &mut Workspace {
        &mut self.held[0]
    }

    /// An instance that stands in the first workspace, of this state and memory, made by somebody else.
    pub fn stands(&mut self, id: &str, status: &str, memory: Value) {
        let one = json!({
            "id": id, "name": format!("by-hand-{id}"), "status": status, "type": "default",
            "region": "us", "resources": { "cpu": 1, "memory": memory, "disk": 1 }, "busy": true,
        });
        self.held[0].instances.insert(id.into(), one);
    }

    /// An instance sleeps when its idle time is over, and is deleted when it has slept its time; a busy one never sleeps.
    fn pass_time(&mut self) {
        let now = self.now;
        for held in &mut self.held {
            held.instances.retain(|_, one| {
                if one["busy"] == true {
                    return true;
                }
                let seconds = |field: &str| one[field].as_u64().unwrap() * 1_000;
                let sleeps = one["made_at"].as_u64().unwrap() + seconds("idle_timeout_seconds");
                let gone = sleeps + seconds("auto_delete_seconds");
                if now >= sleeps {
                    one["status"] = json!("asleep");
                }
                now < gone
            });
        }
    }

    fn shown(&self, one: &Value) -> Value {
        let mut one = one.clone();
        if !self.shows_labels {
            one.as_object_mut().unwrap().remove("labels");
        }
        one
    }

    fn create(&mut self, whose: usize, seen: &Seen) -> Answer {
        let mut one: Value = serde_json::from_slice(&seen.body).unwrap();
        self.made += 1;
        let id = format!("inst-{:04}", self.made);
        let answer = json!({
            "id": id, "name": one["name"], "status": "starting", "type": one["type"],
        });
        one["id"] = json!(id);
        one["status"] = json!("running");
        one["made_at"] = json!(self.now);
        one["created_at"] = json!(moment::write(Moment(self.now)).unwrap());
        self.held[whose].instances.insert(id, one);
        Answer::new(201, answer.to_string())
    }

    fn take(&mut self, whose: usize, on: On, seen: &Seen, fault: Option<Fault>) -> Answer {
        let id = seen.path.rsplit('/').next().unwrap();
        match (on, seen.path.as_str()) {
            (On::Wallet, "/v1/usage") => Answer::new(200, r#"{"data":[]}"#),
            (On::Wallet, _) => Answer::new(200, self.held[whose].billing.to_string()),
            (On::List, "/v1/instances") => {
                let all = self.held[whose].instances.values();
                let all = all.filter(|_| !self.hidden);
                let data: Vec<Value> = all.map(|one| self.shown(one)).collect();
                let more = fault == Some(Fault::More);
                Answer::new(200, json!({ "data": data, "has_more": more }).to_string())
            }
            (On::List, _) => match self.held[whose].instances.get(id) {
                Some(one) => Answer::new(200, self.shown(one).to_string()),
                None => error(404, "not_found"),
            },
            (On::Create, _) => self.create(whose, seen),
            (On::End, _) => match self.held[whose].instances.remove(id) {
                Some(_) => Answer::new(200, r#"{"deleted":true}"#),
                None => error(404, "not_found"),
            },
        }
    }

    fn api(&mut self, seen: &Seen) -> Answer {
        self.pass_time();
        let login = seen.header("authorization").unwrap_or_default();
        let whose = KEYS.iter().position(|key| login == format!("Bearer {key}"));
        // A key in the other host's header opens nothing here.
        let Some(whose) = whose.filter(|_| seen.header("x-agent37-key").is_none()) else {
            self.refused += 1;
            return error(401, "unauthorized");
        };
        let on = match seen.method.as_str() {
            "POST" => On::Create,
            "DELETE" => On::End,
            _ if seen.path.starts_with("/v1/instances") => On::List,
            _ => On::Wallet,
        };
        let fault = self.fault(on);
        match fault {
            Some(Fault::Error(status, code)) => return error(status, code),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            _ => {}
        }
        let said = self.take(whose, on, seen, fault);
        match fault {
            Some(Fault::ReplyLost) => Answer::as_written(vec![]),
            _ => said,
        }
    }

    fn sandbox(&mut self, seen: &Seen) -> Answer {
        let key = seen.header("x-agent37-key").unwrap_or_default().to_owned();
        if !KEYS.contains(&key.as_str()) || seen.header("authorization").is_some() {
            self.refused += 1;
            return error(401, "unauthorized");
        }
        self.commands += 1;
        Answer::new(200, r#"{"stdout":"","stderr":"","exit_code":0}"#)
    }
}

pub struct Agent37 {
    pub api: Service,
    pub sandbox: Service,
    far: Arc<Mutex<Far>>,
}

impl Agent37 {
    pub fn start() -> Agent37 {
        let workspace = || Workspace {
            billing: clean_wallet(),
            instances: BTreeMap::new(),
        };
        let far = Arc::new(Mutex::new(Far {
            now: 0,
            held: [workspace(), workspace()],
            shows_labels: true,
            hidden: false,
            commands: 0,
            refused: 0,
            made: 0,
            faults: VecDeque::new(),
        }));
        let host = |answer: fn(&mut Far, &Seen) -> Answer| {
            let route = |method: &str| {
                let far = Arc::clone(&far);
                Route::new(method, "/*", move |seen| {
                    answer(&mut far.lock().unwrap(), seen)
                })
            };
            Service::start(["GET", "POST", "DELETE", "PUT", "PATCH"].map(route).into())
        };
        Agent37 {
            api: host(Far::api),
            sandbox: host(Far::sandbox),
            far,
        }
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// The requests to the first host so far whose method and path start so.
    pub fn asked(&self, what: &str) -> Vec<Seen> {
        let starts = |seen: &Seen| format!("{} {}", seen.method, seen.path).starts_with(what);
        self.api.seen().into_iter().filter(starts).collect()
    }

    pub fn creates(&self) -> Vec<Seen> {
        self.asked("POST /v1/instances")
    }
}
