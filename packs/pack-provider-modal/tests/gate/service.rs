//! The control apps of two workspaces at Modal, each on a loopback port of its own with its own token. They answer as
//! `ctl/oneiron_ctl.py` does: what was asked is written down first, a refusal of a key is final, and time ends a box.
//! One fault at a time is laid on a request, and what was TAKEN is counted apart from what was asked. The prices are
//! made up.

use core_pack_api::base::hex;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::moment;
use pack_provider_modal::wire;
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub const WS_A: &str = "ws-a";
pub const WS_B: &str = "ws-b";

/// The token of a workspace's control app. No such token exists.
pub fn token_of(workspace: &str) -> &'static str {
    match workspace {
        WS_A => "stand-in-key-0001",
        _ => "stand-in-key-0002",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Version,
    Tariff,
    Meter,
    Create,
    OneBox,
    EndBox,
    Exec,
    ExecRead,
    EndVolume,
}

/// One fault, laid on the next request about one thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Answers this status, and takes nothing.
    Status(u16),
    /// Closes the connection with no answer, and takes nothing.
    Dropped,
    /// Takes the request, and its reply is lost.
    ReplyLost,
    /// Takes the request, and then answers this status.
    TakenThen(u16),
    /// Answers 200 with this.
    Says(Value),
}

pub struct Volume {
    /// The id Modal gave it.
    pub id: String,
    pub size: Option<u64>,
    pub most: u64,
    /// The vault and the lease it was made for; `None`: not by the control app.
    pub made_for: Option<(String, String)>,
}

pub struct Command {
    pub asked: Value,
    pub out: Vec<u8>,
    /// Its exit code and whether its time ran out, once it ended.
    pub end: Option<(i32, bool)>,
}

/// One workspace: what its app says of itself, what stands in it and what it used.
pub struct Workspace {
    pub name: &'static str,
    pub digest: String,
    pub tariff: Value,
    /// By key: what the app wrote down of each create.
    pub boxes: BTreeMap<String, Value>,
    pub volumes: BTreeMap<String, Volume>,
    /// The bytes the app holds for volumes it did not confirm, by name.
    pub pending: BTreeMap<String, u64>,
    pub commands: BTreeMap<(String, String), Command>,
    /// Modal refuses the next creates for its usage limit.
    pub at_its_limit: bool,
    pub billed: &'static str,
    pub credits_applied: &'static str,
    /// The billing report does not name the leases.
    pub unnamed: bool,
    /// What the cycle cost beside the sandboxes.
    pub beside: u64,
    pub whole: bool,
    /// How far what is posted trails.
    pub lag_ms: u64,
    /// Modal says of each charge that it is final, and up to when nothing changes.
    pub certifies: bool,
    pub creates: usize,
    pub ends: usize,
}

const CAP_BYTES: u64 = 1 << 40;

pub fn tariff() -> Value {
    json!({
        "tariff": "modal-2026-12", "dated": "2026-12-01", "currency": "USD", "quantum_s": 1,
        "cpu_per_vcpu_hour_usd": "0.0500", "ram_per_gib_hour_usd": "0.0100",
        "gpu_per_hour_usd": { "t4": "0.5900", "l4": "0.8000", "a10g": "1.1000", "l40s": "1.9000",
            "a100": "2.5000", "h100": "3.5000", "h200": "4.5000", "b200": "6.0000" },
        "control_app_per_container_hour_usd": "0.0500", "control_app_bound_s_per_call": 2,
    })
}

fn written(at: u64) -> Option<String> {
    moment::write(Moment(at))
}

fn usd(micro: u64) -> String {
    format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000)
}

fn error(status: u16, word: &str) -> Answer {
    Answer::new(status, json!({ "error": word }).to_string())
}

impl Workspace {
    fn new(name: &'static str) -> Workspace {
        Workspace {
            name,
            digest: wire::control_app(),
            tariff: tariff(),
            boxes: BTreeMap::new(),
            volumes: BTreeMap::new(),
            pending: BTreeMap::new(),
            commands: BTreeMap::new(),
            at_its_limit: false,
            billed: "0.00",
            credits_applied: "0.00",
            unnamed: false,
            beside: 0,
            whole: true,
            lag_ms: 3_600_000,
            certifies: false,
            creates: 0,
            ends: 0,
        }
    }

    pub fn end(&mut self, key: &str, reason: &str, at: u64) {
        let one = self.boxes.get_mut(key).unwrap();
        one["state"] = json!("terminated");
        (one["reason"], one["ended_at"]) = (json!(reason), json!(written(at)));
        one["_ended"] = json!(at);
    }

    /// A box ends at the time it was made with, or after no use.
    fn pass_time(&mut self, now: u64) {
        let over = |(key, one): (&String, &Value)| {
            let whole = |field: &str| one[field].as_u64();
            let made = whole("_made")?;
            if one["state"] == "terminated" || one["state"] == "refused" {
                return None;
            }
            let hard = made + one["_asked"]["timeout_s"].as_u64()? * 1_000;
            let idle = whole("_touched")? + one["_asked"]["idle_timeout_s"].as_u64()? * 1_000;
            let (at, reason) = match hard <= idle {
                true => (hard, "timeout"),
                false => (idle, "idle_timeout"),
            };
            (at <= now).then(|| (key.clone(), at, reason))
        };
        let ends: Vec<_> = self.boxes.iter().filter_map(over).collect();
        for (key, at, reason) in ends {
            self.end(&key, reason, at);
        }
    }

    fn create(&mut self, asked: &Value, id: String, now: u64) -> Answer {
        let text = |field: &str| asked[field].as_str().unwrap().to_owned();
        let key = text("key");
        if asked["expected_ctl_digest"] != self.digest {
            return error(409, "version_mismatch");
        }
        if let Some(before) = self.boxes.get(&key) {
            if before["_asked"] != *asked {
                return error(409, "key_conflict");
            }
            return Answer::new(200, before.to_string());
        }
        let volumes = asked["volumes"].as_array().unwrap();
        let growth = |one: &Value| one["growth_bytes"].as_u64().unwrap();
        let held = |one: &Volume| one.size.unwrap().max(one.most);
        let number = |field: &str| asked[field].as_u64().unwrap();
        let stands: u64 = self.volumes.values().map(held).sum();
        let pending = asked["pending_bytes"].as_object().unwrap().values();
        let pending: u64 = pending.map(|bytes| bytes.as_u64().unwrap()).sum();
        let asked_for = volumes.iter().map(growth).sum::<u64>();
        let total = stands + pending + asked_for + number("margin_bytes");
        let refusal = if !volumes.is_empty() && total >= CAP_BYTES.min(number("owner_cap_bytes")) {
            Some((409, "volume_cap"))
        } else if now > moment::read(&text("accept_by")).unwrap().0 {
            Some((409, "too_late"))
        } else {
            self.at_its_limit.then_some((402, "usage_limit"))
        };
        if let Some((status, word)) = refusal {
            let row = json!({ "state": "refused", "reason": word, "_asked": asked });
            self.boxes.insert(key, row);
            return error(status, word);
        }
        let mut made = json!({});
        for (at, one) in volumes.iter().enumerate() {
            let volume = Volume {
                id: format!("vo-{id}-{at}"),
                size: Some(0),
                most: growth(one),
                made_for: Some((text("vault"), key.clone())),
            };
            let name = one["name"].as_str().unwrap();
            made[name] = json!(volume.id);
            assert!(self.volumes.insert(name.into(), volume).is_none());
        }
        let row = json!({
            "id": id, "tags": { "oneiron-vault": text("vault"), "oneiron-lease": key },
            "state": "ready", "created_at": written(now), "volumes": made, "_asked": asked, "_made": now, "_touched": now,
        });
        self.creates += 1;
        self.boxes.insert(key, row.clone());
        Answer::new(200, row.to_string())
    }

    fn stands(&self, key: &str) -> bool {
        (self.boxes.get(key)).is_some_and(|one| one["state"] == "ready")
    }

    fn exec(&mut self, key: &str, asked: Value) -> Answer {
        if !self.stands(key) {
            return error(404, "not_found");
        }
        let name = asked["exec"].as_str().unwrap().to_owned();
        let command = Command {
            asked,
            out: Vec::new(),
            end: None,
        };
        let said = json!({ "exec": name, "state": "running" });
        self.commands.entry((key.into(), name)).or_insert(command);
        Answer::new(202, said.to_string())
    }

    fn exec_read(&self, key: &str, name: &str, seen: &Seen) -> Answer {
        let Some(one) =
            (self.commands.get(&(key.into(), name.into()))).filter(|_| self.stands(key))
        else {
            return error(404, "not_found");
        };
        let asked = |name: &str| {
            let query = seen.path.split_once('?').map_or("", |(_, query)| query);
            let value = query.split('&').find_map(|pair| pair.strip_prefix(name));
            value.map_or(0, |value| value.parse::<usize>().unwrap())
        };
        let from = asked("from=").min(one.out.len());
        let to = (from + asked("len=")).min(one.out.len());
        let said = json!({
            "exec": name, "state": if one.end.is_some() { "ended" } else { "running" },
            "exit_code": one.end.map(|end| end.0), "timed_out": one.end.is_some_and(|end| end.1),
            "took_ms": one.end.map(|_| 412), "out_len": one.out.len(),
            "out": hex::encode(&one.out[from..to]), "truncated": to < one.out.len(),
        });
        Answer::new(200, said.to_string())
    }

    fn end_volume(&mut self, name: &str, seen: &Seen) -> Answer {
        let incarnation = seen.path.split_once("?incarnation=").map(|(_, id)| id);
        let Some(one) = self.volumes.get(name) else {
            return Answer::new(200, r#"{"state":"deleted"}"#);
        };
        if incarnation != Some(&one.id) {
            return error(409, "incarnation_mismatch");
        }
        let Some((_, lease)) = &one.made_for else {
            return error(403, "not_scratch");
        };
        if self.stands(lease) {
            return error(409, "mounted");
        }
        self.volumes.remove(name);
        self.ends += 1;
        Answer::new(200, r#"{"state":"deleted"}"#)
    }

    /// What a box cost until a moment, by the made-up prices: no accelerator.
    fn cost(one: &Value, until: u64) -> u64 {
        let to = one["_ended"].as_u64().unwrap_or(until).min(until);
        let asked = &one["_asked"];
        let hour = 50_000 * asked["cpu"].as_u64().unwrap()
            + 10_000 * asked["memory_mib"].as_u64().unwrap() / 1_024;
        (hour * to.saturating_sub(one["_made"].as_u64().unwrap())).div_ceil(3_600_000)
    }

    pub fn meter(&self, now: u64) -> Value {
        let report_end = now.saturating_sub(self.lag_ms);
        let made = || self.boxes.iter().filter(|(_, one)| one["_made"].is_u64());
        let spent = made()
            .map(|(_, one)| Self::cost(one, report_end))
            .sum::<u64>()
            + self.beside;
        let by_lease = made().map(|(key, one)| {
            json!({ "oneiron-lease": key, "cost_usd": usd(if self.unnamed { 0 } else { Self::cost(one, report_end) }),
                "ended_at": one["ended_at"], "final": self.certifies })
        });
        let standing = made().filter(|(key, _)| self.stands(key));
        let volume = |(name, one): (&String, &Volume)| {
            let (vault, lease) = one.made_for.clone().unzip();
            json!({
                "name": name, "incarnation": one.id, "scratch": one.made_for.is_some(),
                "mounted": lease.as_ref().map(|lease| self.stands(lease)),
                "tags": { "oneiron-vault": vault, "oneiron-lease": lease },
                "size_bytes": one.size, "max_bytes": one.most,
                "created_at": "2026-11-02T09:00:00Z", "last_used_at": null,
            })
        };
        json!({
            "workspace": self.name, "as_of": written(now),
            "cycle": { "start": written(0), "end": written(now + 86_400_000) },
            "billing": { "metered_usd": usd(spent), "credits_applied_usd": self.credits_applied,
                "billed_usd": self.billed, "report_end": written(report_end),
                "through": self.certifies.then(|| written(report_end)) },
            "by_lease": by_lease.collect::<Vec<_>>(),
            "sandboxes": standing.map(|(_, one)| one.clone()).collect::<Vec<_>>(),
            "volumes": self.volumes.iter().map(volume).collect::<Vec<_>>(),
            "pending_bytes": self.pending, "whole": self.whole,
            "tariff": self.tariff["tariff"],
        })
    }
}

pub struct Far {
    /// The service's clock, which the test moves beside the vault's.
    pub now: u64,
    workspaces: [Workspace; 2],
    faults: VecDeque<(On, Fault)>,
    made: usize,
}

impl Far {
    pub fn lay(&mut self, on: On, fault: Fault) {
        self.faults.push_back((on, fault));
    }

    /// No fault is laid any more.
    pub fn calm(&mut self) {
        self.faults.clear();
    }

    pub fn of(&mut self, workspace: &str) -> &mut Workspace {
        let mut all = self.workspaces.iter_mut();
        all.find(|one| one.name == workspace).unwrap()
    }

    fn answer(&mut self, workspace: &str, on: On, seen: &Seen) -> Answer {
        let now = self.now;
        // The app of a workspace knows its own token alone.
        let expected = format!("Bearer {}", token_of(workspace));
        if seen.header("Authorization") != Some(&expected) {
            return error(401, "unauthorized");
        }
        let at = self.faults.iter().position(|(about, _)| *about == on);
        let fault = at.and_then(|at| self.faults.remove(at)).map(|(_, f)| f);
        match &fault {
            Some(Fault::Status(status)) => return error(*status, "a fault"),
            Some(Fault::Dropped) => return Answer::as_written(vec![]),
            Some(Fault::Says(value)) => return Answer::new(200, value.to_string()),
            _ => {}
        }
        self.made += 1;
        let id = format!("sb-{:04}", self.made);
        let one = self.of(workspace);
        one.pass_time(now);
        let parts: Vec<&str> = path(seen).split('/').skip(2).collect();
        let named = parts.get(1).copied().unwrap_or_default();
        let asked = || serde_json::from_slice::<Value>(&seen.body).unwrap();
        let said = match on {
            On::Version => Answer::new(
                200,
                json!({ "digest": one.digest, "tariff": one.tariff["tariff"], "api_version": 1,
                    "workspace": one.name })
                .to_string(),
            ),
            On::Tariff => Answer::new(200, one.tariff.to_string()),
            On::Meter => Answer::new(200, one.meter(now).to_string()),
            On::Create => one.create(&asked(), id, now),
            On::OneBox | On::EndBox => match one.boxes.get(named) {
                Some(row) if on == On::EndBox && row["state"] == "ready" => {
                    one.end(named, "user_terminated", now);
                    one.ends += 1;
                    Answer::new(200, one.boxes[named].to_string())
                }
                Some(row) => Answer::new(200, row.to_string()),
                None => error(404, "not_found"),
            },
            On::Exec => one.exec(named, asked()),
            On::ExecRead => one.exec_read(named, parts[3], seen),
            On::EndVolume => one.end_volume(named, seen),
        };
        match fault {
            Some(Fault::ReplyLost) => Answer::as_written(vec![]),
            Some(Fault::TakenThen(status)) => error(status, "a fault"),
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
        ("GET", ["v1", "version"]) => On::Version,
        ("GET", ["v1", "tariff"]) => On::Tariff,
        ("GET", ["v1", "meter"]) if seen.path.contains("?since=") => On::Meter,
        ("POST", ["v1", "sandboxes"]) => On::Create,
        ("GET", ["v1", "sandboxes", _]) => On::OneBox,
        ("DELETE", ["v1", "sandboxes", _]) => On::EndBox,
        ("POST", ["v1", "sandboxes", _, "exec"]) => On::Exec,
        ("GET", ["v1", "sandboxes", _, "exec", _]) => On::ExecRead,
        ("DELETE", ["v1", "volumes", _]) => On::EndVolume,
        _ => return None,
    })
}

pub struct Modal {
    pub a: Service,
    pub b: Service,
    far: Arc<Mutex<Far>>,
}

impl Modal {
    pub fn start() -> Modal {
        let far = Arc::new(Mutex::new(Far {
            now: 0,
            workspaces: [WS_A, WS_B].map(Workspace::new),
            faults: VecDeque::new(),
            made: 0,
        }));
        let app = |workspace: &'static str| {
            let route = |method: &str| {
                let far = far.clone();
                Route::new(method, "/*", move |seen: &Seen| {
                    let mut far = far.lock().unwrap();
                    let on = about(seen);
                    on.map_or_else(
                        || error(404, "no_route"),
                        |on| far.answer(workspace, on, seen),
                    )
                })
            };
            Service::start(["GET", "POST", "DELETE"].map(route).into())
        };
        Modal {
            a: app(WS_A),
            b: app(WS_B),
            far,
        }
    }

    pub fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }

    /// Every request that arrived, in either workspace.
    pub fn seen(&self) -> Vec<Seen> {
        [&self.a, &self.b]
            .iter()
            .flat_map(|app| app.seen())
            .collect()
    }

    /// How many requests about this thing arrived, taken or not.
    pub fn asked(&self, on: On) -> usize {
        let seen = self.seen();
        seen.iter().filter(|seen| about(seen) == Some(on)).count()
    }

    /// The bodies of the requests about this thing.
    pub fn bodies(&self, on: On) -> Vec<Value> {
        let seen = self.seen();
        let these = seen.iter().filter(|seen| about(seen) == Some(on));
        these
            .map(|seen| serde_json::from_slice(&seen.body).unwrap())
            .collect()
    }
}
