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
const SECRETS: [&str; 6] = ["secret", "private", "res-1", "pretender", "co-9", "https"];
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

/// Both parts from one frozen cutoff: checked, open, page-linked matches in profile rank then key
/// order, open real-resident finds by score, then newest, then id in the first 24 hour window; Item 45's
/// 10 and 5 with their extra counts; nothing private is kept or handed on; one accepted message stamps
/// the day and advances both cursors together, and a quiet day sends nothing.
#[test]
fn both_parts_from_one_cutoff_with_item_45_defaults_and_nothing_private() {
    let mut h = House::new();
    let cut = h.cutoff;
    let mut rows: Vec<Value> = (0..12)
        .map(|n| matched(&format!("k{n:02}"), n % 4, cut - n, &format!("r{n}")))
        .collect();
    let mut closed = matched("closed", 0, cut - 5, "r-closed");
    closed["open"] = json!(false);
    let mut unchecked = matched("unchecked", 0, cut - 5, "r-unchecked");
    unchecked["checked"] = json!("unknown");
    rows.extend([closed, unchecked, matched("off-page", 0, cut - 5, "r-off")]);
    rows.push(matched("after-cutoff", 0, cut + 5, "r-late"));
    let linked: Vec<String> = (0..12).map(|n| format!("r{n}")).collect();
    let mut linked: Vec<&str> = linked.iter().map(String::as_str).collect();
    linked.extend(["r-closed", "r-unchecked", "r-late"]);
    h.put("pages", page("g7", &linked, &["f0", "f1"], false));
    h.put("matches", json!({"rows": rows}));
    let mut finds: Vec<Value> = (0..7)
        .map(|n| find(&format!("f{n}"), n % 3, cut - n * 1_000))
        .collect();
    let mut pretender = find("pretender", 9, cut - 10);
    pretender["actor"] = json!("pretender");
    let mut shut = find("shut", 9, cut - 10);
    shut["status"] = json!("closed");
    let mut partner = find("partner", 9, cut - 10);
    partner["source"] = json!("partner");
    finds.extend([find("old", 9, cut - 25 * HOUR), pretender, shut, partner]);
    h.put("finds", json!({"rows": finds}));

    let handle = h.composed(DAY, json!({}));
    let envelope = h.envelope(&handle);
    let expected = [
        "Job k00, Acme #row-r0",
        "Job k04, Acme #row-r4",
        "Job k08, Acme #row-r8",
        "Job k01, Acme #row-r1",
        "Job k05, Acme #row-r5",
        "Job k09, Acme #row-r9",
        "Job k02, Acme #row-r2",
        "Job k06, Acme #row-r6",
        "Job k10, Acme #row-r10",
        "Job k03, Acme #row-r3",
        "Find f2, Grants #find-f2",
        "Find f5, Grants #find-f5",
        "Find f1, Grants #find-f1",
        "Find f4, Grants #find-f4",
        "Find f0, Grants #find-f0",
    ];
    assert_eq!(envelope["entries"], json!(expected));
    let sections = envelope["sections"].as_array().expect("sections");
    let extra: Vec<&Value> = sections.iter().map(|section| &section["extra"]).collect();
    assert_eq!(extra, [&json!(2), &json!(2)]);
    let pictures = envelope["pictures"].as_array().expect("pictures");
    let counts: Vec<&Value> = pictures.iter().map(|panel| &panel["count"]).collect();
    assert_eq!(counts, [&json!(12), &json!(7)]);
    let waters = json!({"listing_cursor": cut, "find_cursor": cut});
    assert_eq!(envelope["high_waters"], waters);
    assert_eq!(h.handoffs, 0, "composing hands nothing on");
    assert!(h.areas.get("digest").is_none(), "composing stamps nothing");

    let accepted = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&accepted), "done", "{accepted}");
    assert_eq!(accepted["outputs"], json!({"digest": h.pin("digest")}));
    assert_eq!(h.handoffs, 1);
    let digest = h.digest();
    assert_eq!(h.cursors(), json!([cut, cut]));
    let event = envelope["event_id"].as_str().expect("an event").to_string();
    assert_eq!(digest["accepted_day"], DAY);
    assert_eq!(digest["custody_ref"], format!("item-{event}"));
    assert_eq!(digest["delivered"], true);
    let binding = h.records[&event].0.clone();
    assert_eq!(binding["envelope"], handle);
    assert_eq!(binding["day"], DAY);
    assert_eq!(binding["route"], h.route);
    assert_eq!(binding["high_waters"], waters);
    let kept = [
        envelope.to_string(),
        digest.to_string(),
        binding.to_string(),
    ]
    .concat();
    for secret in SECRETS {
        assert!(!kept.contains(secret), "{secret} was kept: {kept}");
    }

    let again = h.compose(DAY, json!({}));
    assert_eq!(
        again["outputs"],
        json!({}),
        "one accepted message a day: {again}"
    );
    assert_eq!(
        h.hand("accept", DAY, &handle),
        accepted,
        "a replay answers the same"
    );
    let quiet = h.compose(NEXT, json!({}));
    assert_eq!(House::status(&quiet), "done", "{quiet}");
    assert_eq!(quiet["outputs"], json!({}));
    assert_eq!(
        h.digest(),
        digest,
        "a quiet day sends nothing and stamps nothing"
    );
    assert_eq!(h.handoffs, 1);
}

/// Limits come from the port's context on every run; one side is enough; a failed part waits with its
/// own cursor; a failed page names its previous generation as stale and the finds still go.
#[test]
fn context_limits_one_side_and_a_failed_part_or_page_stand_alone() {
    let mut h = House::new();
    let cut = h.cutoff;
    h.limits = json!({"phone_matches": 2, "phone_finds": 1});
    let rows: Vec<Value> = (0..3)
        .map(|n| matched(&format!("k{n}"), n, cut - 50, &format!("r{n}")))
        .collect();
    h.put("pages", page("g5", &["r0", "r1", "r2"], &[], false));
    h.put("matches", json!({"rows": rows}));
    h.put(
        "finds",
        json!({"rows": [find("a", 1, cut - 9), find("b", 2, cut - 9)]}),
    );

    h.limits["initial_finds_hours"] = json!(0);
    let quiet = h.compose(DAY, json!({"unavailable": ["matches"]}));
    assert_eq!(House::status(&quiet), "done");
    assert_eq!(quiet["outputs"], json!({}));
    h.limits["initial_finds_hours"] = json!(1);
    let handle = h.composed(DAY, json!({"unavailable": ["matches"]}));
    let envelope = h.envelope(&handle);
    assert_eq!(envelope["entries"], json!(["Find b, Grants #find-b"]));
    assert_eq!(envelope["sections"][0]["extra"], 1);
    let unavailable = "Matches unavailable: they wait for the next digest";
    assert_eq!(envelope["notes"], json!([unavailable]));
    assert_eq!(House::status(&h.hand("accept", DAY, &handle)), "done");
    assert_eq!(
        h.cursors(),
        json!([null, cut]),
        "the failed part keeps its cursor"
    );

    h.cutoff = cut + 100;
    h.put("pages", page("g4", &["r0", "r1", "r2"], &[], true));
    h.put("finds", json!({"rows": [find("c", 1, cut + 50)]}));
    let handle = h.composed(NEXT, json!({}));
    let envelope = h.envelope(&handle);
    assert_eq!(envelope["entries"], json!(["Find c, Grants #find-c"]));
    let stale = "Matches page stale (previous generation g4): matches wait for the next page";
    assert_eq!(envelope["notes"], json!([stale]));
    assert_eq!(House::status(&h.hand("accept", NEXT, &handle)), "done");
    assert_eq!(h.cursors(), json!([null, cut + 100]));

    h.cutoff = cut + 200;
    h.put("pages", page("g6", &["r0", "r1", "r2"], &[], false));
    let handle = h.composed("2026-12-20", json!({}));
    let envelope = h.envelope(&handle);
    let two = ["Job k0, Acme #row-r0", "Job k1, Acme #row-r1"];
    assert_eq!(envelope["entries"], json!(two), "the waiting matches come");
    assert_eq!(envelope["sections"][0]["extra"], 1);
    assert_eq!(
        envelope["high_waters"],
        json!({"listing_cursor": cut + 200})
    );
    h.limits = json!({"phone_matches": 3});
    let handle = h.composed("2026-12-20", json!({}));
    let entries = h.envelope(&handle)["entries"].clone();
    assert_eq!(entries.as_array().expect("entries").len(), 3, "{entries}");
    assert_eq!(h.handoffs, 2);
}

/// A lost acknowledgement is never sent again: the stage reads back the counterparty's record of that
/// very event or stays unknown; a changed day, hash or route, another event or a HELD string settles
/// nothing; the outstanding day composes nothing new.
#[test]
fn a_lost_ack_is_read_back_or_stays_unknown_and_never_resent() {
    let mut h = House::new();
    let cut = h.cutoff;
    h.put("pages", page("g2", &["r1"], &[], false));
    h.put("matches", json!({"rows": [matched("a", 1, cut - 5, "r1")]}));
    let handle = h.composed(DAY, json!({}));
    let event = h.envelope(&handle)["event_id"]
        .as_str()
        .expect("an event")
        .to_string();
    h.lose_ack = true;
    let lost = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&lost), "unknown", "{lost}");
    h.lose_ack = false;
    assert_eq!(h.handoffs, 1);

    let crossed = h.records.remove(&event).expect("the handoff crossed");
    let again = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&again), "unknown", "{again}");
    let read = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&read), "unknown", "{read}");
    assert_eq!(
        h.handoffs, 1,
        "no automatic re-send, even after an empty lookup"
    );
    let blocked = h.compose(DAY, json!({}));
    assert_eq!(House::status(&blocked), "held", "{blocked}");
    assert_eq!(blocked["outputs"], json!({}));
    assert_eq!(h.cursors(), json!([null, null]));

    let reply = crossed.1.clone();
    h.records.insert(event.clone(), crossed);
    let original = h.route.clone();
    h.route["to"] = json!("someone-else");
    let rerouted = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&rerouted), "conflict");
    assert_eq!(h.cursors(), json!([null, null]));
    h.route = original;

    let mut day = reply.clone();
    day["receipt"]["binding"]["day"] = json!(NEXT);
    let mut hash = reply.clone();
    hash["receipt"]["binding"]["hash"] = json!("0".repeat(64));
    let mut route = reply.clone();
    route["receipt"]["binding"]["route"]["to"] = json!("another person");
    let mut other = reply.clone();
    other["receipt"]["event_id"] = json!("event-9");
    let mut inconsistent = reply.clone();
    inconsistent["status"] = json!("held");
    h.forged = Some(inconsistent);
    let read = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&read), "held");
    assert_eq!(h.cursors(), json!([null, null]));
    let mut not_durable = reply.clone();
    not_durable["receipt"]["durable"] = json!(false);
    let held = json!({"status": "held", "receipt": "HELD", "ref": null});
    for forged in [day, hash, route, other] {
        h.forged = Some(forged.clone());
        let read = h.hand("recover", DAY, &handle);
        assert_eq!(House::status(&read), "conflict", "{forged}: {read}");
        assert_eq!(read["outputs"], json!({}));
        assert_eq!(h.cursors(), json!([null, null]), "{forged}");
    }
    for (forged, expected_status) in [(not_durable, "unknown"), (held, "held")] {
        h.forged = Some(forged.clone());
        let read = h.hand("recover", DAY, &handle);
        assert_eq!(House::status(&read), expected_status, "{forged}: {read}");
        assert_eq!(read["outputs"], json!({}));
        assert_eq!(h.cursors(), json!([null, null]), "{forged}");
    }
    h.forged = None;

    let mut tampered = h.envelope(&handle);
    tampered["high_waters"]["find_cursor"] = json!(cut + 999);
    let tampered_ref = h.fill("envelope", &tampered);
    let tampered_handle = json!({"ref": tampered_ref, "rev": "1"});
    let conflict = h.hand("recover", DAY, &tampered_handle);
    assert_eq!(House::status(&conflict), "conflict", "{conflict}");

    let read = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&read), "done", "{read}");
    assert_eq!(h.cursors(), json!([cut, null]));
    assert_eq!(h.digest()["accepted_day"], DAY);
    assert_eq!(h.digest()["custody_ref"], format!("item-{event}"));
    assert_eq!(h.handoffs, 1);
}

/// A proved quiet hold consumes the day's slot without counting as delivered and advances the included
/// cursor atomically with the stamp; releasing that same item marks delivered without composing another;
/// a definite reject clears the reservation and advances nothing; a HELD string is no receipt.
#[test]
fn a_quiet_hold_uses_the_slot_and_a_reject_advances_nothing() {
    let mut h = House::new();
    let cut = h.cutoff;
    h.put("finds", json!({"rows": [find("q", 1, cut - 5)]}));
    h.verdict = Verdict::QuietHold;
    let handle = h.composed(DAY, json!({}));
    let event = h.envelope(&handle)["event_id"]
        .as_str()
        .expect("an event")
        .to_string();
    let held = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&held), "held", "{held}");
    let digest = h.digest();
    assert_eq!(digest["accepted_day"], DAY);
    assert_eq!(digest["delivered"], false);
    assert_eq!(digest["custody_ref"], format!("item-{event}"));
    assert_eq!(
        h.cursors(),
        json!([null, cut]),
        "included cursor advances atomically with the quiet-hold slot"
    );
    let again = h.compose(DAY, json!({}));
    assert_eq!(
        again["outputs"],
        json!({}),
        "the held slot is used: {again}"
    );
    let next_quiet = h.compose(NEXT, json!({}));
    assert_eq!(
        next_quiet["outputs"],
        json!({}),
        "held finds are not duplicated next day: {next_quiet}"
    );

    let envelope = h.envelope(&handle);
    h.deliver(&envelope);
    let released = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&released), "done", "{released}");
    assert_eq!(h.digest()["delivered"], true);
    assert_eq!(h.cursors(), json!([null, cut]));
    assert_eq!(h.compose(DAY, json!({}))["outputs"], json!({}));
    assert_eq!(h.handoffs, 1);

    h.cutoff = cut + 100;
    h.put("finds", json!({"rows": [find("r", 1, cut + 50)]}));
    h.verdict = Verdict::Refused;
    let first = h.composed(NEXT, json!({}));
    let before = h.digest();
    let rev_before = h.pin("digest");
    let rejected = h.hand("accept", NEXT, &first);
    assert_eq!(House::status(&rejected), "refused", "{rejected}");
    assert_eq!(h.digest(), before, "a reject advances nothing");
    assert_ne!(h.pin("digest"), rev_before, "reserved then released");
    assert_eq!(h.digest()["pending"], json!({}));
    let refused = h.envelope(&first);
    let id = refused["event_id"].as_str().expect("an event");
    h.records
        .remove(id)
        .expect("discard the refusal before testing the hold");

    h.verdict = Verdict::NotDurable;
    let second = h.composed(NEXT, json!({}));
    let quiet = h.hand("accept", NEXT, &second);
    assert_eq!(House::status(&quiet), "held", "{quiet}");
    assert_eq!(quiet["outputs"], json!({}), "a HELD string settles nothing");
    assert_eq!(
        h.cursors(),
        json!([null, cut]),
        "a HELD string is no receipt"
    );
    assert_eq!(h.digest()["accepted_day"], DAY);
    assert_eq!(h.digest()["pending"][id]["envelope"], second);
    assert_eq!(h.handoffs, 3);

    let envelope = h.envelope(&second);
    h.deliver(&envelope);
    let proved = h.hand("recover", NEXT, &second);
    assert_eq!(House::status(&proved), "done", "{proved}");
    assert_eq!(h.cursors(), json!([null, cut + 100]));
    assert_eq!(h.digest()["accepted_day"], NEXT);
    assert_eq!(h.handoffs, 3);
}

/// A pause stops composing and sending; a body field cannot speak for the caller; only the lead's
/// addressed route or a coordinator's scoped custody for the lead hands the envelope on, never the Owner;
/// a changed route is another binding; a one-off keeps its own id outside the daily stamp.
#[test]
fn a_pause_routes_and_rights_are_checked_before_anything_crosses() {
    let mut h = House::new();
    let cut = h.cutoff;
    h.put("finds", json!({"rows": [find("o", 1, cut - 5)]}));
    h.rights["paused"] = json!(true);
    let paused = h.compose(DAY, json!({}));
    assert_eq!(House::status(&paused), "held", "{paused}");
    assert_eq!(paused["outputs"], json!({}));
    h.rights["paused"] = json!(false);
    let handle = h.composed(DAY, json!({}));
    h.rights["paused"] = json!(true);
    assert_eq!(House::status(&h.hand("accept", DAY, &handle)), "held");
    h.rights["paused"] = json!(false);

    let bad = h.compose(DAY, json!({"principal": "private caller"}));
    assert_eq!(House::status(&bad), "refused", "{bad}");
    assert!(!bad.to_string().contains("private"), "{bad}");
    let mut sneaky = h.args(DAY, "daily", &["pages", "finds"], json!({}));
    sneaky["limits"] = json!({"phone_finds": 99});
    assert_eq!(House::status(&h.stage("compose", &sneaky)), "refused");
    h.rights = json!({"digest": true, "paused": false});
    let blind = h.compose(DAY, json!({}));
    assert_eq!(
        blind["outputs"],
        json!({}),
        "no residents right, no finds: {blind}"
    );
    h.rights = json!({"digest": false, "residents": ["res-1"], "paused": false});
    assert_eq!(House::status(&h.compose(DAY, json!({}))), "refused");
    h.rights["digest"] = json!(true);

    h.route = Value::Null;
    let unaddressed = h.hand("accept", DAY, &handle);
    assert_eq!(
        House::status(&unaddressed),
        "refused",
        "the lead's route is addressed"
    );
    h.principal = "Ann";
    h.route = json!({"kind": "addressed", "from": "Ann", "to": "person-lead"});
    let owner = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&owner), "refused", "never as the Owner");
    let composed = h.compose(DAY, json!({}));
    assert_eq!(
        House::status(&composed),
        "refused",
        "never the Owner's own output"
    );
    h.principal = "person-desk";
    h.route = json!({"kind": "addressed", "from": "person-desk", "to": "Ann"});
    let direct = h.hand("accept", DAY, &handle);
    assert_eq!(
        House::status(&direct),
        "refused",
        "a coordinator keeps custody for the lead"
    );
    h.route = json!({"kind": "bus", "from": "person-desk", "to": "person-lead"});
    assert_eq!(House::status(&h.hand("accept", DAY, &handle)), "refused");
    assert_eq!(h.handoffs, 0, "nothing crossed");
    h.route = Value::Null;
    let custody = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&custody), "done", "{custody}");
    let route = json!({"kind": "custody", "from": "person-desk", "to": "person-lead"});
    let event = h.envelope(&handle)["event_id"].clone();
    let event = event.as_str().expect("an event");
    assert_eq!(h.records[event].0["route"], route);
    h.principal = "person-lead";
    h.route = json!({"kind": "addressed", "from": "person-lead", "to": "Ann"});
    let changed = h.hand("accept", DAY, &handle);
    assert_eq!(House::status(&changed), "conflict", "{changed}");
    let other = h.hand("accept", NEXT, &handle);
    assert_eq!(House::status(&other), "refused", "{other}");
    assert_eq!(h.handoffs, 1);

    h.cutoff = cut + 100;
    h.put("finds", json!({"rows": [find("x", 1, cut + 50)]}));
    let args = h.args(DAY, "one-off", &["pages", "matches", "finds"], json!({}));
    let once = h.stage("compose", &args);
    assert_eq!(House::status(&once), "done", "{once}");
    let envelope = once["outputs"]["envelope"].clone();
    let accept = json!({"day": DAY, "mode": "one-off", "cutoff_ms": h.cutoff,
        "inputs": {"envelope": envelope}, "body": {}});
    let sent = h.stage("accept", &accept);
    assert_eq!(House::status(&sent), "done", "{sent}");
    let id = h.envelope(&envelope)["event_id"].clone();
    let digest = h.digest();
    assert_eq!(digest["one_offs"], json!([id]));
    assert_eq!(digest["accepted_day"], DAY);
    assert_eq!(h.cursors(), json!([null, cut + 100]));
    assert_eq!(h.stage("accept", &accept), sent, "one id, once");
    assert_eq!(h.handoffs, 2);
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

/// Across interruption and pause, compose and accept hold without re-sending while recover still
/// observes and settles the counterparty's durable record; static event ids and advancing cutoffs
/// across days never collide.
#[test]
fn counterparty_records_are_observed_across_interruption_and_pause() {
    let mut h = House::new();
    h.static_event = true;
    let cut = h.cutoff;
    h.put("finds", json!({"rows": [find("p", 1, cut - 5)]}));
    let handle = h.composed(DAY, json!({}));
    h.lose_ack = true;
    let lost = h.hand("accept", DAY, &handle);
    h.lose_ack = false;
    assert_eq!(House::status(&lost), "unknown", "{lost}");
    assert_eq!(h.cursors(), json!([null, null]));
    assert!(h.digest()["accepted_day"].is_null());

    h.rights["paused"] = json!(true);
    assert_eq!(House::status(&h.compose(DAY, json!({}))), "held");
    assert_eq!(House::status(&h.hand("accept", DAY, &handle)), "held");
    assert_eq!(h.handoffs, 1);

    let observed = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&observed), "held", "{observed}");
    assert_eq!(observed["outputs"], json!({}));
    assert_eq!(h.cursors(), json!([null, null]));
    assert!(h.digest()["accepted_day"].is_null());
    assert_eq!(h.handoffs, 1);
    assert!(h.lookups >= 1);

    h.rights["paused"] = json!(false);
    let recovered = h.hand("recover", DAY, &handle);
    assert_eq!(House::status(&recovered), "done", "{recovered}");
    assert_eq!(h.cursors(), json!([null, cut]));
    assert_eq!(h.digest()["accepted_day"], DAY);
    assert_eq!(h.handoffs, 1);
    h.cutoff = cut + 86_400_000;
    h.limits = json!({"initial_finds_hours": 12});
    h.put("finds", json!({"rows": [find("p2", 2, cut + 500)]}));
    let next = h.composed(NEXT, json!({}));
    assert_eq!(House::status(&h.hand("accept", NEXT, &next)), "done");
    assert_eq!(h.cursors(), json!([null, cut + 86_400_000]));
    assert_eq!(h.digest()["accepted_day"], NEXT);
    assert_eq!(h.handoffs, 2);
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
fn an_unproved_hold_reserves_the_day_until_delivery_is_observed() {
    let mut h = House::new();
    let (first, rival) = daily_pair(&mut h);
    h.verdict = Verdict::NotDurable;
    assert_eq!(House::status(&h.hand("accept", DAY, &first)), "held");
    h.verdict = Verdict::Delivered;
    assert_reserved(&mut h, &first, &rival);
    assert_eq!(House::status(&h.hand("accept", DAY, &first)), "held");
    h.deliver(&h.envelope(&first));
    assert_recovered_once(&mut h, &first);
}

#[test]
fn a_failed_digest_save_after_handoff_leaves_the_day_reserved() {
    for (failure, status) in [
        (json!({"status": "conflict"}), "conflict"),
        (json!({"status": "held"}), "held"),
        (Value::Null, "unknown"),
    ] {
        let mut h = House::new();
        let (first, rival) = daily_pair(&mut h);
        h.failed_save = Some(failure);
        let result = h.hand("accept", DAY, &first);
        assert_eq!(House::status(&result), status, "{result}");
        assert!(h.failed_save.is_none());
        assert_reserved(&mut h, &first, &rival);
        assert_recovered_once(&mut h, &first);
    }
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

#[test]
fn concurrent_accepts_on_one_revision_cross_only_one_handoff() {
    let mut h = House::new();
    h.put("digest", json!({"listing_cursor": NOW - 10}));
    let (first, rival) = daily_pair(&mut h);
    h.racing_accept = Some(first.clone());
    let lost = h.hand("accept", DAY, &rival);
    assert_eq!(House::status(&lost), "conflict", "{lost}");
    assert_eq!(h.handoffs, 1);
    assert_eq!(h.records.len(), 1);
    assert_eq!(h.digest()["accepted"]["envelope"], first);
    assert_eq!(h.cursors(), json!([NOW, null]));
}

#[test]
fn recovery_cannot_apply_a_receipt_over_an_existing_day_stamp() {
    let mut h = House::new();
    let (first, _) = daily_pair(&mut h);
    h.lose_ack = true;
    assert_eq!(House::status(&h.hand("accept", DAY, &first)), "unknown");
    // A different event already consumed the day before this receipt was recovered.
    let mut stamped = h.digest();
    stamped["accepted_day"] = json!(DAY);
    h.put("digest", stamped.clone());
    let blocked = h.hand("recover", DAY, &first);
    assert_eq!(House::status(&blocked), "refused", "{blocked}");
    assert_eq!(h.digest(), stamped);
    assert_eq!(h.handoffs, 1);
}
