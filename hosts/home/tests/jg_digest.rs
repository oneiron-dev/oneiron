//! Item 45 through the real door: the production stage `tools/house/jobs_grants/digest.py`, run by path
//! under `python3 -I`, against a temporary `oneiron run` vault. The test is the host. Its port keeps the
//! stage's records (the digest record, every envelope) and its inputs (pages, matches, finds) in rows of
//! `workspace.folder`, each read and saved by an enrolled seat with its own key at the seats' side, its
//! arguments on `--args-stdin`; a second seat without the grant is denied. It also plays the counterparty
//! of the handoff and counts every handoff and lookup that crosses the boundary.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const STAGE: &str = "tools/house/jobs_grants/digest.py";
const DAY: &str = "2026-12-18";
const NEXT: &str = "2026-12-19";
const NOW: u64 = 1_797_600_000_000;
const HOUR: u64 = 3_600_000;
const FILE: &str = "record.json";
fn program(door: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(PROGRAM)
        .args(args)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_AS")
        .env_remove("ONEIRON_SESSION")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut stdin = child.stdin.take().expect("its standard input");
    let input = input.to_vec();
    let writer = std::thread::spawn(move || drop(stdin.write_all(&input)));
    let output = child.wait_with_output().expect("the program ends");
    writer.join().expect("the input is handed over");
    output
}

fn said(output: &Output) -> String {
    format!(
        "exit {:?}: {} {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn path(at: &Path) -> &str {
    at.to_str().expect("a path in UTF-8")
}

/// A vault of its own, served by `oneiron run` with the seats' side of its door, `workspace` installed.
struct Vault {
    dir: tempfile::TempDir,
    host: Child,
    id: String,
    machine: String,
    place: String,
}

impl Vault {
    fn new() -> Vault {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let (data, keys) = (dir.path().join("vault"), dir.path().join("keys"));
        let made = program(
            &keys.join("door"),
            &["make", path(&data), path(&keys), "--first-person", "Ann"],
            b"",
        );
        assert!(made.status.success(), "make: {}", said(&made));
        // `made vault <id> on machine <id>, commit N`
        let printed = String::from_utf8_lossy(&made.stdout).into_owned();
        let word_after = |name: &str| {
            let mut words = printed.split_whitespace().skip_while(|word| *word != name);
            let word = words.nth(1).expect("the id after its name");
            word.trim_end_matches(',').to_string()
        };
        let (id, machine) = (word_after("vault"), word_after("machine"));
        let log = |name: &str| std::fs::File::create(dir.path().join(name)).expect("a log");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(&data)
            .arg(&keys)
            .arg("--seats")
            .arg(dir.path().join("seats"))
            .stdout(log("host.out"))
            .stderr(log("host.err"))
            .spawn()
            .expect("the host starts");
        let mut vault = Vault {
            dir,
            host,
            id,
            machine,
            place: String::new(),
        };
        let start = Instant::now();
        while UnixStream::connect(vault.door()).is_err()
            || UnixStream::connect(vault.seats()).is_err()
        {
            assert!(vault.host.try_wait().expect("the host").is_none());
            assert!(start.elapsed() < Duration::from_secs(30), "the door opens");
            std::thread::sleep(Duration::from_millis(20));
        }
        vault.owners(&["install", "code"]);
        vault.owners(&["install", "workspace"]);
        let place = program(&vault.door(), &["id"], b"");
        assert!(place.status.success(), "id: {}", said(&place));
        vault.place = String::from_utf8_lossy(&place.stdout).trim().to_string();
        vault
    }

    fn door(&self) -> PathBuf {
        self.dir.path().join("keys").join("door")
    }

    fn seats(&self) -> PathBuf {
        self.dir.path().join("seats")
    }

    /// An act of the Owner's at his side of the door, done.
    fn owners(&self, args: &[&str]) -> Value {
        let output = program(&self.door(), args, b"");
        assert!(output.status.success(), "{args:?}: {}", said(&output));
        let reply: Value = serde_json::from_slice(&output.stdout).expect("an answer");
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    /// The Owner lets a seat in with its own enrolled key; `member` gives it the folder's verbs.
    fn let_in(&self, label: &str, member: bool) -> PathBuf {
        let invite = json!({"kind": "Agent", "label": label, "lasts": 86_400_000,
            "by_link": false, "asks_account": false});
        let invited = self.owners(&["call", "people.invite", &invite.to_string()]);
        let person = invited["output"]["person"].as_str().expect("a person");
        let accept = json!({"invitation": invited["output"]["invitation"]});
        self.owners(&["call", "people.accept", &accept.to_string()]);
        if member {
            let role = json!({"holder": {"kind": "Person", "id": person}, "role": "member",
                "reach": "Vault"});
            self.owners(&["call", "grant.give_role", &role.to_string()]);
        }
        let named = json!({"agent": person, "machine": self.machine, "moved_from": null});
        self.owners(&["call", "machine.name_agent", &named.to_string()]);
        let folder = self.dir.path().join(format!("key-{label}"));
        let made = program(
            &self.door(),
            &["key", "new", path(&folder), "--person", person],
            b"",
        );
        assert!(made.status.success(), "key new: {}", said(&made));
        let made: Value = serde_json::from_slice(&made.stdout).expect("the key's enrolment");
        let enrol_args = made["args_raw"].as_str().expect("its arguments");
        let call = format!("enrol {label}");
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            &call,
            "--args-raw",
            enrol_args,
        ];
        let enrolled = program(&self.door(), &enrol, b"");
        let enrolled: Value = serde_json::from_slice(&enrolled.stdout).expect("an answer");
        if enrolled["answer"] == "held" {
            self.confirm(&enrolled);
            let start = Instant::now();
            while serde_json::from_slice::<Value>(&program(&self.door(), &enrol, b"").stdout)
                .expect("an answer")["answer"]
                != "done"
            {
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "enrolled in time"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
        } else {
            assert_eq!(enrolled["answer"], "done", "people.enrol_key: {enrolled}");
        }
        folder
    }

    /// The Owner's one confirm of a held act: the ask its receipt opened, answered yes.
    fn confirm(&self, held: &Value) {
        let changed = held["receipt"]["changed"].as_array().expect("changed rows");
        let hex = |key: &Value| -> String {
            let bytes = key.as_array().expect("key bytes");
            bytes
                .iter()
                .map(|b| format!("{:02x}", b.as_u64().expect("a byte")))
                .collect()
        };
        let ask = changed
            .iter()
            .find(|row| row["table"] == "checkin.ask")
            .map(|row| hex(&row["key"]))
            .expect("the held act opened an ask");
        let open = self.owners(&["call", "checkin.open_asks", "null"]);
        let open = open["output"].as_array().expect("open asks");
        let effect = &open
            .iter()
            .find(|a| a["ask"] == ask.as_str())
            .expect("open")["effect"];
        let yes = json!({"ask": ask, "reply": "ApproveOnce", "proof": "ConfirmByHand",
            "effect": effect});
        self.owners(&["call", "checkin.answer", &yes.to_string()]);
    }

    /// A call of a seat, proved by its own key at the seats' side, its arguments on standard input.
    fn as_seat(&self, key: &Path, verb: &str, args: &Value) -> Output {
        let line = [
            "--as",
            path(key),
            "call",
            verb,
            "--place",
            &self.place,
            "--args-stdin",
        ];
        program(&self.seats(), &line, args.to_string().as_bytes())
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

fn done_output(output: &Output, what: &str) -> Value {
    assert!(output.status.success(), "{what}: {}", said(output));
    let reply: Value = serde_json::from_slice(&output.stdout).expect("an answer");
    assert_eq!(reply["answer"], "done", "{what}: {reply}");
    reply["output"].clone()
}

/// What the counterparty answers a new handoff with.
#[derive(Clone, Copy, PartialEq)]
enum Verdict {
    Delivered,
    QuietHold,
    NotDurable,
    Refused,
}

/// The counterparty's durable receipt for one handoff, echoing its kind, event and binding.
fn receipt(kind: &Value, event: &str, binding: &Value, status: &str) -> Value {
    let item = format!("item-{event}");
    let receipt = json!({"kind": kind, "event_id": event, "binding": binding, "ref": item,
        "status": status, "durable": true, "recoverable": status == "held",
        "delivered": status == "done"});
    json!({"status": status, "receipt": receipt, "ref": item})
}

/// The host of the stage: its port over a real vault, and the counterparty.
struct House {
    vault: Vault,
    seat: PathBuf,
    areas: BTreeMap<String, String>,
    revs: BTreeMap<String, u64>,
    fills: usize,
    lead: &'static str,
    principal: &'static str,
    route: Value,
    rights: Value,
    limits: Value,
    cutoff: u64,
    events: u64,
    static_event: bool,
    verdict: Verdict,
    lose_ack: bool,
    stop_after_handoff: bool,
    failed_save: Option<Value>,
    racing_accept: Option<Value>,
    records: BTreeMap<String, (Value, Value)>,
    forged: Option<Value>,
    handoffs: usize,
    lookups: usize,
}

fn matched(key: &str, rank: u64, changed: u64, row: &str) -> Value {
    json!({"key": key, "row_id": row, "cluster": "c-1", "first_ms": changed,
        "changed_ms": changed, "open": true, "checked": "open", "company_id": "co-9",
        "rank": rank, "new": true, "href": "https://private.example/job",
        "fields": {"title": format!("Job {key}"), "company": "Acme", "pay": "secret pay"},
        "readings": {"note": "secret reading"}})
}

fn find(id: &str, score: u64, at: u64) -> Value {
    json!({"id": id, "actor": "res-1", "at_ms": at, "source": "resident", "status": "open",
        "score": score, "fields": {"title": format!("Find {id}"), "company": "Grants"}})
}

/// The rendered page: its generation, the stable anchors of its rows and filed finds, and whether it
/// is a previous generation kept because the newer one failed.
fn page(generation: &str, rows: &[&str], filed: &[&str], stale: bool) -> Value {
    let mut anchors = serde_json::Map::new();
    for row in rows {
        anchors.insert(row.to_string(), json!(format!("#row-{row}")));
    }
    for id in filed {
        anchors.insert(format!("filed-{id}"), json!(format!("#find-{id}")));
    }
    json!({"generation": generation, "anchors": anchors, "stale": stale})
}

impl House {
    fn new() -> House {
        let vault = Vault::new();
        let seat = vault.let_in("stage", true);
        let mut house = House {
            vault,
            seat,
            areas: BTreeMap::new(),
            revs: BTreeMap::new(),
            fills: 0,
            lead: "person-lead",
            principal: "person-lead",
            route: json!({"kind": "addressed", "from": "person-lead", "to": "Ann"}),
            rights: json!({"digest": true, "residents": ["res-1"], "paused": false}),
            limits: json!({}),
            cutoff: NOW,
            events: 0,
            static_event: false,
            verdict: Verdict::Delivered,
            lose_ack: false,
            stop_after_handoff: false,
            failed_save: None,
            racing_accept: None,
            records: BTreeMap::new(),
            forged: None,
            handoffs: 0,
            lookups: 0,
        };
        house.put("pages", page("g1", &[], &[], false));
        house.put("matches", json!({"rows": []}));
        house.put("finds", json!({"rows": []}));
        house
    }

    fn text(kind: &str, rev: u64, data: &Value) -> String {
        json!({"kind": kind, "rev": rev.to_string(), "data": data}).to_string()
    }

    /// A new row of the folder holding one record; its area is the record's ref.
    fn fill(&mut self, kind: &str, data: &Value) -> String {
        let files = json!({"files": [{"path": FILE, "text": House::text(kind, 1, data)}]});
        let filled = self
            .vault
            .as_seat(&self.seat, "workspace.folder.fill", &files);
        let area = done_output(&filled, "workspace.folder.fill")["area"].clone();
        let area = area.as_str().expect("an area").to_string();
        self.revs.insert(area.clone(), 1);
        self.fills += 1;
        area
    }

    /// The row's record as the vault holds it now.
    fn read_area(&self, kind: &str, area: &str) -> Value {
        let args = json!({"area": area, "path": FILE});
        let read = self
            .vault
            .as_seat(&self.seat, "workspace.folder.read", &args);
        let reply: Value = serde_json::from_slice(&read.stdout).unwrap_or(Value::Null);
        if !read.status.success() || reply["answer"] != "done" {
            return json!({"status": "refused", "reason": "no such record"});
        }
        let text = reply["output"]["file"]["text"].as_str().expect("its text");
        let held: Value = serde_json::from_str(text).expect("a record");
        if held["kind"] != kind {
            return json!({"status": "refused", "reason": "no such record"});
        }
        json!({"ref": area, "rev": held["rev"], "data": held["data"]})
    }

    /// The port's read: a pinned ref, or none for the current digest record.
    fn read(&self, kind: &str, reference: &Value) -> Value {
        let area = match (reference.as_str(), self.areas.get("digest")) {
            (Some(area), _) => area.to_string(),
            (None, Some(area)) if kind == "digest" => area.clone(),
            (None, _) => return json!({"status": "held", "reason": "missing"}),
        };
        self.read_area(kind, &area)
    }

    /// The port's commit: a new row without a ref, else saved only on the expected revision.
    fn commit(&mut self, kind: &str, reference: &Value, base: &Value, data: &Value) -> Value {
        let Some(area) = reference.as_str() else {
            if kind == "digest" && self.areas.contains_key("digest") {
                return json!({"status": "conflict", "reason": "the record exists"});
            }
            let area = self.fill(kind, data);
            if kind == "digest" {
                self.areas.insert("digest".to_string(), area.clone());
            }
            return json!({"ref": area, "rev": "1"});
        };
        if self.read_area(kind, area).get("rev") != Some(base) {
            return json!({"status": "conflict", "reason": "the revision moved"});
        }
        let rev = self.revs[area] + 1;
        let files = json!({"area": area, "files": [{"path": FILE,
            "text": House::text(kind, rev, data)}]});
        let saved = self
            .vault
            .as_seat(&self.seat, "workspace.folder.save", &files);
        done_output(&saved, "workspace.folder.save");
        self.revs.insert(area.to_string(), rev);
        json!({"ref": area, "rev": rev.to_string()})
    }

    /// The host writes an input, as its own writer would.
    fn put(&mut self, name: &str, data: Value) {
        match self.areas.get(name).cloned() {
            None => {
                let area = self.fill(name, &data);
                self.areas.insert(name.to_string(), area);
            }
            Some(area) => {
                let base = json!(self.revs[&area].to_string());
                let saved = self.commit(name, &json!(area), &base, &data);
                assert!(saved.get("rev").is_some(), "{saved}");
            }
        }
    }

    fn pin(&self, name: &str) -> Value {
        let area = &self.areas[name];
        json!({"ref": area, "rev": self.revs[area].to_string()})
    }

    fn digest(&self) -> Value {
        self.read("digest", &Value::Null)["data"].clone()
    }

    fn cursors(&self) -> Value {
        let digest = self.digest();
        json!([digest["listing_cursor"], digest["find_cursor"]])
    }

    fn envelope(&self, handle: &Value) -> Value {
        let area = handle["ref"].as_str().expect("an envelope's ref");
        self.read_area("envelope", area)["data"].clone()
    }

    fn context(&self) -> Value {
        let event = if self.static_event {
            "event-static".to_string()
        } else {
            format!("event-{}", self.events)
        };
        json!({"vault": self.vault.id, "place": self.vault.place, "room": "kitchen",
            "lead": self.lead, "principal": self.principal, "route": self.route,
            "rights": self.rights, "now_ms": NOW, "stop_revision": "1", "limits": self.limits,
            "policy_revision": "1", "event_id": event})
    }

    /// The counterparty: one record an event; the same binding again is answered the same.
    fn handoff(&mut self, kind: &Value, event: &Value, binding: &Value) -> Value {
        self.handoffs += 1;
        let event = event.as_str().expect("an event").to_string();
        if let Some((kept, reply)) = self.records.get(&event) {
            return if kept == binding {
                reply.clone()
            } else {
                json!({"status": "conflict", "receipt": null, "ref": null})
            };
        }
        let reply = match self.verdict {
            Verdict::Delivered => receipt(kind, &event, binding, "done"),
            Verdict::QuietHold => receipt(kind, &event, binding, "held"),
            Verdict::NotDurable => json!({"status": "held", "receipt": "HELD", "ref": null}),
            Verdict::Refused => json!({"status": "refused", "receipt": null, "ref": null}),
        };
        self.records.insert(event, (binding.clone(), reply.clone()));
        reply
    }

    /// The counterparty's record of an event, read back; or what it forges.
    fn lookup(&mut self, event: &Value) -> Value {
        self.lookups += 1;
        if let Some(forged) = &self.forged {
            return forged.clone();
        }
        match self.records.get(event.as_str().expect("an event")) {
            Some((_, reply)) => reply.clone(),
            None => json!({"status": "unknown", "receipt": null, "ref": null}),
        }
    }

    /// The counterparty delivers the item it holds for an event, under the same binding.
    fn deliver(&mut self, envelope: &Value) {
        let event = envelope["event_id"].as_str().expect("an event");
        let (binding, reply) = self.records.get_mut(event).expect("a handoff");
        *reply = receipt(&envelope["kind"], event, binding, "done");
    }

    fn serve(&mut self, method: &str, p: &[Value]) -> Option<Value> {
        let kind = || p[0].as_str().expect("a kind");
        Some(match method {
            "context" => self.context(),
            "read" => {
                if kind() == "finds" {
                    let residents = self.rights["residents"].as_array();
                    assert!(
                        residents.is_some_and(|all| !all.is_empty()),
                        "no read of the finds without the residents right"
                    );
                }
                let snapshot = self.read(kind(), &p[1]);
                // Both stages read the same revision. Run the rival before returning this read.
                if kind() == "digest"
                    && let Some(first) = self.racing_accept.take()
                {
                    let won = self.hand("accept", DAY, &first);
                    assert_eq!(Self::status(&won), "done", "{won}");
                }
                snapshot
            }
            "commit" => {
                if kind() == "digest"
                    && self.handoffs > 0
                    && let Some(reply) = self.failed_save.take()
                {
                    return Some(reply);
                }
                self.commit(kind(), &p[1], &p[2], &p[3])
            }
            "handoff" => {
                let reply = self.handoff(&p[0], &p[1], &p[2]);
                if self.stop_after_handoff {
                    return None;
                }
                if self.lose_ack {
                    return Some(json!({"status": "unknown", "receipt": null, "ref": null}));
                }
                reply
            }
            "lookup" => self.lookup(&p[1]),
            _ => panic!("no such port call: {method}"),
        })
    }

    /// One isolated run of the stage under a new event; Null when its port cut it off mid-call.
    fn stage(&mut self, op: &str, args: &Value) -> Value {
        self.events += 1;
        let mut child = Command::new("python3")
            .args(["-I", STAGE])
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").expect("a PATH"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 starts");
        let to_stage = child.stdin.as_mut().expect("its input");
        let mut from_stage = BufReader::new(child.stdout.take().expect("its output"));
        writeln!(to_stage, "{}", json!({"op": op, "args": args})).expect("the request");
        let mut line = String::new();
        loop {
            line.clear();
            if from_stage.read_line(&mut line).expect("a line") == 0 {
                panic!("the stage ended without a result: {:?}", child.wait());
            }
            let message: Value = serde_json::from_str(&line).expect("a JSON line");
            if let Some(result) = message.get("result") {
                assert!(child.wait().expect("its end").success());
                let keys: Vec<&String> = result.as_object().expect("an object").keys().collect();
                assert_eq!(keys, ["data", "outputs", "reason", "status"], "{result}");
                assert!(result["data"].is_null(), "unexpected disclosure: {result}");
                if result["status"] == "refused" {
                    assert_eq!(result["outputs"], json!({}));
                }
                return result.clone();
            }
            let params = message["params"].as_array().expect("params").clone();
            let Some(reply) = self.serve(message["port"].as_str().expect("a call"), &params) else {
                child.kill().expect("the stage is stopped");
                assert!(!child.wait().expect("its end").success());
                return Value::Null;
            };
            if reply.is_null() {
                // Lose the reply to the save: the stage sees EOF, not a status.
                drop(child.stdin.take());
            } else {
                let input = child.stdin.as_mut().expect("the port is still open");
                writeln!(input, "{reply}").expect("the reply");
            }
        }
    }

    fn args(&self, day: &str, mode: &str, names: &[&str], body: Value) -> Value {
        let inputs: serde_json::Map<String, Value> = names
            .iter()
            .map(|name| (name.to_string(), self.pin(name)))
            .collect();
        json!({"day": day, "mode": mode, "cutoff_ms": self.cutoff, "inputs": inputs,
            "body": body})
    }

    fn compose(&mut self, day: &str, body: Value) -> Value {
        let args = self.args(day, "daily", &["pages", "matches", "finds"], body);
        self.stage("compose", &args)
    }

    /// A composed envelope's handle.
    fn composed(&mut self, day: &str, body: Value) -> Value {
        let result = self.compose(day, body);
        assert_eq!(result["status"], "done", "{result}");
        assert_eq!(result["outputs"].as_object().expect("outputs").len(), 1);
        result["outputs"]["envelope"].clone()
    }

    fn hand(&mut self, op: &str, day: &str, envelope: &Value) -> Value {
        let args = json!({"day": day, "mode": "daily", "cutoff_ms": self.cutoff,
            "inputs": {"envelope": envelope}, "body": {}});
        self.stage(op, &args)
    }

    fn status(result: &Value) -> &str {
        result["status"].as_str().expect("a status")
    }
}

/// The vault denies a second caller without the grant, read and save alike, and shows it nothing; a
/// pinned input changed under the stage is a conflict and nothing is kept.
#[test]
fn the_vault_denies_a_second_unauthorised_caller_and_pins_hold() {
    let mut h = House::new();
    let cut = h.cutoff;
    h.put("finds", json!({"rows": [find("z", 1, cut - 5)]}));
    let handle = h.composed(DAY, json!({}));
    assert_eq!(House::status(&h.hand("accept", DAY, &handle)), "done");
    let stranger = h.vault.let_in("stranger", false);
    let area = handle["ref"].as_str().expect("an area").to_string();
    let read = h.vault.as_seat(
        &stranger,
        "workspace.folder.read",
        &json!({"area": area, "path": FILE}),
    );
    let save = json!({"area": area, "files": [{"path": FILE, "text": "{}"}]});
    let saved = h.vault.as_seat(&stranger, "workspace.folder.save", &save);
    for denied in [&read, &saved] {
        let all = said(denied);
        let reply: Value = serde_json::from_slice(&denied.stdout).unwrap_or(Value::Null);
        assert_ne!(reply["answer"], "done", "{all}");
        assert!(
            all.contains("grant.") || all.contains("gate."),
            "denied by name: {all}"
        );
        assert!(!all.contains("Find z"), "shown nothing: {all}");
    }
    assert_eq!(
        h.envelope(&handle)["entries"],
        json!(["Find z, Grants #find-z"])
    );

    let before = (h.digest(), h.fills);
    h.cutoff = cut + 100;
    let args = h.args(
        NEXT,
        "daily",
        &["pages", "matches", "finds", "digest"],
        json!({}),
    );
    h.put("finds", json!({"rows": [find("y", 1, cut + 50)]}));
    let raced = h.stage("compose", &args);
    assert_eq!(House::status(&raced), "conflict", "{raced}");
    assert_eq!(raced["outputs"], json!({}));
    assert_eq!((h.digest(), h.fills), before, "nothing kept");
    let args = h.args(
        NEXT,
        "daily",
        &["pages", "matches", "finds", "digest"],
        json!({}),
    );
    let fresh = h.stage("compose", &args);
    assert_eq!(House::status(&fresh), "done", "{fresh}");
    assert_eq!(h.handoffs, 1);
}

// Compose disjoint parts in separate runs. A cursor lock alone cannot protect the day's slot.
fn daily_pair(h: &mut House) -> (Value, Value) {
    h.put("pages", page("g2", &["r1"], &[], false));
    h.put("matches", json!({"rows": [matched("a", 1, NOW - 5, "r1")]}));
    h.put("finds", json!({"rows": [find("b", 1, NOW - 5)]}));
    let first = h.composed(DAY, json!({"unavailable": ["finds"]}));
    let rival = h.composed(DAY, json!({"unavailable": ["matches"]}));
    (first, rival)
}

fn assert_reserved(h: &mut House, first: &Value, rival: &Value) {
    let envelope = h.envelope(first);
    let event = envelope["event_id"].as_str().expect("an event");
    let digest = h.digest();
    assert_eq!(digest["pending"][event]["day"], DAY);
    assert_eq!(digest["pending"][event]["envelope"], *first);
    assert!(digest["accepted_day"].is_null());
    assert_eq!(digest["settled"], json!({}));
    assert_eq!(h.cursors(), json!([null, null]));

    let blocked = h.compose(DAY, json!({}));
    assert_eq!(House::status(&blocked), "held", "{blocked}");
    assert_eq!(blocked["outputs"], json!({}));
    assert_eq!(h.envelope(rival)["event_id"], event);
    let other = h.hand("accept", DAY, rival);
    assert_eq!(House::status(&other), "conflict", "{other}");
    assert_eq!(h.digest(), digest);
    assert_eq!(h.handoffs, 1);
}

fn assert_recovered_once(h: &mut House, first: &Value) {
    let lookups = h.lookups;
    let recovered = h.hand("recover", DAY, first);
    assert_eq!(House::status(&recovered), "done", "{recovered}");
    let digest = h.digest();
    assert_eq!(digest["pending"], json!({}));
    assert_eq!(digest["accepted_day"], DAY);
    assert_eq!(digest["accepted"]["envelope"], *first);
    assert_eq!(digest["delivered"], true);
    assert_eq!(digest["settled"].as_object().unwrap().len(), 1);
    assert_eq!(h.cursors(), json!([NOW, null]));
    assert_eq!(h.hand("recover", DAY, first), recovered);
    assert_eq!(h.compose(DAY, json!({}))["outputs"], json!({}));
    assert_eq!(h.lookups, lookups + 1);
    assert_eq!(h.handoffs, 1);
    assert_eq!(h.records.len(), 1);
}

#[test]
fn a_mid_call_stop_after_handoff_cannot_reopen_the_day() {
    let mut h = House::new();
    let (first, rival) = daily_pair(&mut h);
    h.stop_after_handoff = true;
    assert!(h.hand("accept", DAY, &first).is_null());
    h.stop_after_handoff = false;
    assert_reserved(&mut h, &first, &rival);
    assert_recovered_once(&mut h, &first);
}
