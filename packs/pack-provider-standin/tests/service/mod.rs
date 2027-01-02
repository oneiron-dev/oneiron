//! The stand-in's service: a provider of boxes on a loopback port. What it made stands between calls, one fault at a
//! time is laid on it, and what it TOOK is counted apart from what it was asked: a create whose reply was lost was
//! taken once.
//!
//! A test of another pack takes this file by `#[path]`; it needs `proofs-outside-service`, `serde_json` and the labels
//! of `forms-compute`.

use forms_compute::kit::label;
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// The key the service knows its customer by. No such key exists.
pub const LOGIN: &[u8] = b"standin-login-made-up-for-the-tests";

/// What a request is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum On {
    Quote,
    Meter,
    List,
    OneBox,
    Ended,
    Create,
    End,
    Exec,
    ExecRead,
}

/// One fault, laid on the next request about one thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answers this status, and takes nothing.
    Status(u16),
    /// Takes the request, and then answers this status.
    TakenThen(u16),
    /// Closes the connection with no answer, and takes nothing.
    Dropped,
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Says in so many words that it made nothing and will not.
    Refuses,
    /// A listing or a meter that is not whole: it says so, and shows nothing of what stands.
    Partial,
    /// A reading that reaches only as far as this many milliseconds ago.
    Behind(u64),
}

/// What the service holds.
#[derive(Default)]
pub struct Far {
    /// The service's clock, which the test moves beside the vault's.
    pub now: u64,
    pub offers: Vec<Value>,
    pub boxes: BTreeMap<String, Value>,
    /// Ended boxes, by id.
    pub ends: BTreeMap<String, Value>,
    pub volumes: BTreeMap<String, Value>,
    pub postings: Vec<Value>,
    pub funds: Vec<Value>,
    pub execs: BTreeMap<String, Value>,
    /// How many rows one page of the meter holds.
    pub page: usize,
    /// What it took: one for each change it made.
    pub taken: BTreeMap<On, usize>,
    faults: VecDeque<(On, Fault)>,
    /// The answer of each change, by its key: the key a second time is the same answer, and no second change.
    replies: BTreeMap<String, Value>,
    /// Names it said `never` of: no create is taken under one again.
    closed: Vec<String>,
}

impl Far {
    pub fn took(&self, on: On) -> usize {
        self.taken.get(&on).copied().unwrap_or(0)
    }

    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    fn fault(&mut self, on: On) -> Option<Fault> {
        let at = self.faults.iter().position(|(about, _)| *about == on)?;
        self.faults.remove(at).map(|(_, fault)| fault)
    }

    /// A box ends, by a request or by its own hard end: it is billed for the whole time it stood.
    fn end(&mut self, id: &str, at: u64) {
        let Some(one) = self.boxes.remove(id) else {
            return;
        };
        let stood = at - one["created"].as_u64().unwrap();
        let name = one["labels"][label::LEASE].clone();
        self.postings.push(json!({
            "id": format!("posting-{}", self.postings.len()), "lease": name,
            "unit_class": "credit", "unit": "compute.credit.usd_micro",
            "amount": stood * one["per_hour"].as_u64().unwrap() / 3_600_000,
            "at": at, "settled": true,
        }));
        let end = json!({ "id": id, "name": name, "at": at, "billed_ms": stood });
        self.ends.insert(id.to_owned(), end);
    }

    /// What the clock did since the last request: boxes whose time is over are gone.
    fn pass_time(&mut self) {
        let over = |one: &&Value| one["ends_at"].as_u64().unwrap() <= self.now;
        let over: Vec<(String, u64)> = (self.boxes.values().filter(over))
            .map(|one| (text(one, "id"), one["ends_at"].as_u64().unwrap()))
            .collect();
        for (id, at) in over {
            self.end(&id, at);
        }
    }

    fn named(&self, name: &str) -> Option<&Value> {
        let called = |one: &&Value| one["labels"][label::LEASE] == name;
        self.boxes
            .get(name)
            .or_else(|| self.boxes.values().find(called))
    }

    fn create(&mut self, asked: &Value) -> Value {
        let name = text(asked, "name");
        if self.closed.contains(&name) {
            return json!({ "refused": true });
        }
        let id = format!("box-{}", self.took(On::Create));
        let class = &asked["class"];
        let rate = self.offers.iter().find(|one| &one["class"] == class);
        let one = json!({
            "id": id, "incarnation": format!("{id}-at-{}", self.now), "labels": asked["labels"],
            "class": class, "region": asked["region"], "phase": "running",
            "address": format!("{id}.boxes.example.invalid"), "created": self.now,
            "since": self.now, "last_used": null, "per_hour": rate.unwrap()["per_hour"],
            "ends_at": self.now + asked["run_ms"].as_u64().unwrap(),
        });
        self.boxes.insert(id, one.clone());
        one
    }

    /// Takes one change under its key, once.
    fn change(&mut self, on: On, seen: &Seen) -> Option<Value> {
        // The create is known by its name, a command by its id, an end by its own.
        let asked: Value = serde_json::from_slice(&seen.body).unwrap_or_default();
        let key = match on {
            On::Create => text(&asked, "name"),
            On::Exec => text(&asked, "id"),
            _ => query(seen, "op"),
        };
        if let Some(reply) = self.replies.get(&key) {
            return Some(reply.clone());
        }
        let parts: Vec<&str> = path(seen).split('/').skip(3).collect();
        let reply = match (on, seen.method.as_str(), parts.as_slice()) {
            (On::Create, ..) => self.create(&asked),
            (On::Exec, _, [id, _]) => {
                self.boxes.get(*id)?;
                let out = format!("ran {}\n", asked["command"]);
                let ran = json!({ "state": "exited", "exit": 0, "took_ms": 12, "out": out });
                self.execs.insert(text(&asked, "id"), ran.clone());
                ran
            }
            (On::End, "POST", [id, _]) => {
                let now = self.now;
                let one = self.boxes.get_mut(*id)?;
                (one["phase"], one["since"]) = (json!("stopped"), json!(now));
                json!({ "stopped": true })
            }
            (On::End, _, [id]) if seen.path.starts_with("/v1/volumes/") => {
                self.volumes.remove(*id)?;
                json!({ "deleted": true })
            }
            (On::End, _, [id]) => {
                let same = text(self.boxes.get(*id)?, "incarnation") == query(seen, "incarnation");
                same.then_some(())?;
                self.end(id, self.now);
                json!({ "deleted": true })
            }
            _ => return None,
        };
        if reply["refused"] != true {
            *self.taken.entry(on).or_default() += 1;
        }
        self.replies.insert(key, reply.clone());
        Some(reply)
    }

    /// Answers a read; `None`: 404, and nothing more is said.
    fn read(&mut self, on: On, seen: &Seen, fault: Option<Fault>) -> Option<Value> {
        let behind = match fault {
            Some(Fault::Behind(ms)) => ms,
            _ => 0,
        };
        let (as_of, whole) = (self.now - behind, fault != Some(Fault::Partial));
        let last = path(seen).rsplit('/').next()?;
        match on {
            On::Quote => {
                let (class, region) = (query(seen, "class"), query(seen, "region"));
                let fits = |one: &&Value| {
                    (class.is_empty() || one["class"] == class)
                        && (region.is_empty() || one["region"] == region)
                };
                let offers: Vec<&Value> = self.offers.iter().filter(fits).collect();
                Some(json!({ "as_of": as_of, "offers": offers }))
            }
            On::List => {
                let name = query(seen, "name");
                let called = |one: &&Value| one["labels"][label::LEASE] == name;
                let boxes: Vec<&Value> = self
                    .boxes
                    .values()
                    .filter(called)
                    .filter(|_| whole)
                    .collect();
                Some(json!({ "as_of": as_of, "whole": whole, "boxes": boxes }))
            }
            On::OneBox => self.named(last).cloned(),
            On::Ended => {
                let ended = |one: &&Value| one["name"] == last;
                let end = self
                    .ends
                    .get(last)
                    .or_else(|| self.ends.values().find(ended));
                end.or_else(|| self.replies.get(last)).cloned()
            }
            On::ExecRead => self.execs.get(last).cloned(),
            On::Meter => Some(self.meter(seen, as_of, whole)),
            On::Create | On::End | On::Exec => None,
        }
    }

    /// The postings up to the watermark, a page at a time; what stands comes with the first page.
    fn meter(&self, seen: &Seen, as_of: u64, whole: bool) -> Value {
        let from: usize = query(seen, "cursor").parse().unwrap_or(0);
        let since: u64 = query(seen, "since").parse().unwrap();
        let counted = |one: &&Value| (since..=as_of).contains(&one["at"].as_u64().unwrap());
        let all: Vec<&Value> = self
            .postings
            .iter()
            .filter(counted)
            .filter(|_| whole)
            .collect();
        let to = (from + self.page).min(all.len());
        let first = whole && from == 0;
        json!({
            "sequence": as_of, "as_of": self.now, "through": as_of, "whole": whole,
            "next": (to < all.len()).then(|| to.to_string()),
            "postings": &all[from.min(to)..to], "funds": self.funds,
            "boxes": self.boxes.values().filter(|_| first).collect::<Vec<_>>(),
            "volumes": self.volumes.values().filter(|_| first).collect::<Vec<_>>(),
            "cash": "impossible", "auto_top_up": false, "tariff": "the tariff of the tests",
        })
    }

    fn answer(&mut self, on: On, seen: &Seen) -> Answer {
        self.pass_time();
        let login = format!("Bearer {}", std::str::from_utf8(LOGIN).unwrap());
        if seen.header("Authorization") != Some(&login) {
            return Answer::new(401, "");
        }
        let fault = self.fault(on);
        match fault {
            Some(Fault::Status(status)) => return Answer::new(status, "{}"),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            Some(Fault::Refuses) => return Answer::new(200, r#"{"refused":true}"#),
            _ => {}
        }
        let said = match on {
            On::Create | On::End | On::Exec => self.change(on, seen),
            _ => self.read(on, seen, fault),
        };
        match (fault, said) {
            (Some(Fault::ReplyLost), _) => Answer::as_written(vec![]),
            (Some(Fault::TakenThen(status)), _) => Answer::new(status, "{}"),
            (_, Some(said)) => Answer::new(200, said.to_string()),
            (_, None) => self.not_found(on, seen),
        }
    }

    /// Of a name nothing stands under, it says for certain that nothing will.
    fn not_found(&mut self, on: On, seen: &Seen) -> Answer {
        let name = path(seen).rsplit('/').next().unwrap();
        // The name of a box, and no id of one nor the key of an end.
        let known = self.named(name).is_some() || self.ends.values().any(|one| one["name"] == name);
        if matches!(on, On::OneBox | On::Ended) && name.starts_with('l') && !known {
            self.closed.push(name.to_owned());
            return Answer::new(404, r#"{"never":true}"#);
        }
        Answer::new(404, "{}")
    }
}

fn text(value: &Value, field: &str) -> String {
    value[field].as_str().unwrap_or_default().to_owned()
}

fn path(seen: &Seen) -> &str {
    seen.path.split('?').next().unwrap()
}

/// A value of the query, as it was sent. The tests send none that is escaped.
fn query(seen: &Seen, name: &str) -> String {
    let pairs = seen.path.split_once('?').map_or("", |(_, pairs)| pairs);
    let mut values = pairs.split('&').filter_map(|pair| pair.split_once('='));
    let found = values.find(|(called, _)| *called == name);
    found.map_or(String::new(), |(_, value)| value.to_owned())
}

/// What a request is about, by its method and path.
fn about(seen: &Seen) -> Option<On> {
    let parts: Vec<&str> = path(seen).split('/').skip(2).collect();
    Some(match (seen.method.as_str(), parts.as_slice()) {
        ("GET", ["quote"]) => On::Quote,
        ("GET", ["meter"]) => On::Meter,
        ("GET", ["boxes"]) => On::List,
        ("GET", ["boxes", _]) => On::OneBox,
        ("GET", ["boxes", _, "exec", _]) => On::ExecRead,
        ("GET", ["ends", _]) => On::Ended,
        ("POST", ["boxes"]) => On::Create,
        ("POST", ["boxes", _, "exec"]) => On::Exec,
        ("POST", ["boxes", _, "stop"]) | ("DELETE", ["boxes" | "volumes", _]) => On::End,
        _ => return None,
    })
}

/// The service and what it holds.
pub struct StandIn {
    pub service: Service,
    far: Arc<Mutex<Far>>,
}

impl StandIn {
    pub fn start() -> StandIn {
        let far = Far {
            page: 2,
            offers: vec![
                listing("small", 2, 4_096, 90_000),
                listing("large", 16, 65_536, 1_200_000),
            ],
            funds: vec![json!({
                "tranche": "opening", "unit_class": "credit", "unit": "compute.credit.usd_micro",
                "granted": 5_000_000, "remaining": 5_000_000, "drain_order": 0, "ends_at": null,
            })],
            ..Far::default()
        };
        let far = Arc::new(Mutex::new(far));
        let route = |method: &str| {
            let far = far.clone();
            Route::new(method, "/v1/*", move |seen: &Seen| {
                let mut far = far.lock().unwrap();
                about(seen).map_or_else(|| Answer::new(404, ""), |on| far.answer(on, seen))
            })
        };
        let service = Service::start(["GET", "POST", "DELETE"].map(route).into());
        StandIn { service, far }
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// How many requests about this thing arrived, taken or not.
    pub fn asked(&self, on: On) -> usize {
        let seen = self.service.seen();
        seen.iter().filter(|seen| about(seen) == Some(on)).count()
    }
}

/// A listing in millionths of the unit an hour, good for a long time.
pub fn listing(class: &str, threads: u32, memory_mib: u64, per_hour: u64) -> Value {
    json!({
        "class": class, "region": "here", "threads": threads, "memory_mib": memory_mib,
        "disk_mib": 20_480, "per_hour": per_hour, "disk_per_hour": 1_000, "rounding_ms": 1_000,
        "startup_ms": 30_000, "teardown_ms": 60_000, "expires": 4_000_000_000_000_u64,
        "cash": "impossible",
    })
}
