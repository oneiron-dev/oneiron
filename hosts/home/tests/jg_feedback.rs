//! Owner verdicts, whole-store search and the Owner's reminder list (row
//! jg-owner-verdicts-and-task-read): the stage `tools/house/jobs_grants/feedback.py`, run by
//! `python3 -I -B` and imported by its file path, judges each call through a stand-in port whose
//! documents are folder areas of a real vault (`workspace.folder.fill`, `read` and `save` through
//! `oneiron call ... --place ... --args-stdin`). The context the port hands over is the test's:
//! who calls, the route, the rights, the clock and the limits. A second caller of the vault, let
//! in by the Owner with no grant, is refused by the vault itself, and the stage takes that for a
//! refusal, never for an empty document. Read operations commit nothing; a filed verdict and a
//! changed reminder are one commit each.

use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const FEEDBACK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/house/jobs_grants/feedback.py"
);

/// The stand-in port, in Python: a document is one folder area of the vault, its one file the
/// JSON of its revision and its data; the commit reads the revision first and refuses to write
/// over another one (`conflict`).
const PORT: &str = r#"
import importlib.util
import json
import subprocess
import sys


class Port:
    def __init__(self, request):
        self.program = request["program"]
        self.place = request["place"]
        self.seat = request["seat"]
        self.given = request["context"]
        self.commits = []

    def context(self):
        return json.loads(json.dumps(self.given))

    def call(self, action, body):
        seat = ["--as", self.seat] if self.seat else []
        argv = [self.program, *seat, "call", "workspace.folder." + action,
                "--place", self.place, "--args-stdin"]
        out = subprocess.run(argv, input=json.dumps(body), capture_output=True, text=True)
        try:
            reply = json.loads(out.stdout)
        except ValueError:
            reply = {}
        if out.returncode == 0 and reply.get("answer") == "done":
            return "done", reply["output"]
        return ("held" if reply.get("answer") == "held" else "refused"), None

    def read(self, kind, ref):
        status, output = self.call("read", {"area": ref, "path": kind + ".json"})
        if status != "done":
            return {"status": status, "reason": "the vault did not give the document"}
        document = json.loads(output["file"]["text"])
        return {"status": "done", "ref": ref, "rev": document["rev"], "data": document["data"]}

    def commit(self, kind, ref, expected_rev, data):
        self.commits.append(kind)
        if ref is None:
            return self.write("fill", None, "1", kind, data)
        now = self.read(kind, ref)
        if now["status"] != "done":
            return {"status": now["status"], "reason": "the document could not be read"}
        if now["rev"] != expected_rev:
            return {"status": "conflict", "reason": "the document moved on"}
        return self.write("save", ref, str(int(now["rev"]) + 1), kind, data)

    def write(self, action, ref, rev, kind, data):
        text = json.dumps({"rev": rev, "data": data}, sort_keys=True)
        body = {"files": [{"path": kind + ".json", "text": text}]}
        if ref is not None:
            body["area"] = ref
        status, output = self.call(action, body)
        if status != "done":
            return {"status": status, "reason": "the vault did not take the document"}
        return {"status": "done", "ref": output["area"], "rev": rev}

    def handoff(self, kind, event_id, binding):
        return {"status": "unknown", "receipt": None, "ref": None}

    def lookup(self, kind, event_id):
        return {"status": "unknown", "reason": "no handoff service"}


def load(path):
    spec = importlib.util.spec_from_file_location("feedback", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


request = json.load(sys.stdin)
port = Port(request)
if request["op"] == "port.commit":
    handle = request["handle"] or {"ref": None, "rev": None}
    reply = port.commit(request["kind"], handle["ref"], handle["rev"], request["data"])
elif request["op"] == "port.read":
    reply = port.read(request["kind"], request["handle"]["ref"])
else:
    reply = load(request["feedback"]).run(request["op"], request["args"], port)
print(json.dumps({"reply": reply, "commits": port.commits}))
"#;

/// 2026-12-19 12:00 in Tokyo.
const T0: u64 = 1_797_649_200_000;
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// 2026-12-20 23:59 and 2026-12-21 23:59 in Tokyo (+09:00): where a due date alone lands.
const DUE_20TH: u64 = 1_797_778_740_000;
const DUE_21ST: u64 = 1_797_865_140_000;
const RIGHTS: [&str; 5] = ["store-read", "vote", "votes", "task-change", "task-read"];
const LEVELS: [&str; 6] = ["yes", "high maybe", "maybe", "low maybe", "no", "undecided"];
/// What a store row holds that no answer may show.
const RAW: &str = "RAW-PAYLOAD-7c1e: private scoring notes";

/// Who calls the vault for the port: the Owner, or the second caller he let in with no grant.
#[derive(Clone, Copy)]
enum Seat {
    Owner,
    Stranger,
}

/// A vault in a folder of its own, served by `oneiron run` with both sides of its door, the packs
/// `code` and `workspace` installed, and a second caller let in with no grant.
struct Home {
    machine: Machine,
    program: PathBuf,
    host: Option<Child>,
    seats: PathBuf,
    place: String,
    stranger: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

impl Home {
    fn start() -> Home {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "{made:?}");
        let seats = machine.folder().join("seats");
        let mut home = Home {
            machine,
            program,
            host: None,
            seats,
            place: door::new_world_place(),
            stranger: PathBuf::new(),
        };
        home.run_host();
        for pack in ["code", "workspace"] {
            let out = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, home.door()),
            );
            assert!(out.status.success(), "install {pack}: {out:?}");
        }
        home.stranger = home.let_in_a_stranger();
        home
    }

    /// What the host says, kept beside the vault's folders while the test runs.
    fn log(&self) -> File {
        let path = self.machine.folder().join("host.log");
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap()
    }

    fn door(&self) -> PathBuf {
        door::door_in(&self.machine.keys())
    }

    fn run_host(&mut self) {
        let host = Command::new(&self.program)
            .arg("run")
            .arg(self.machine.data())
            .arg(self.machine.keys())
            .arg("--seats")
            .arg(&self.seats)
            .stdout(Stdio::null())
            .stderr(self.log())
            .spawn()
            .unwrap();
        let host = self.host.insert(host);
        let start = Instant::now();
        while UnixStream::connect(door::door_in(&self.machine.keys())).is_err()
            || UnixStream::connect(&self.seats).is_err()
        {
            assert!(host.try_wait().unwrap().is_none(), "the host ended");
            assert!(start.elapsed() < Duration::from_secs(60), "no door");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The vault closed by the host's own stop and opened again, cold, on the same folders.
    fn reopen(&mut self) {
        let stopping = door::ask(&self.door(), "stop", &json!({})).unwrap();
        assert_eq!(stopping["result"]["stopping"], true, "{stopping}");
        let ended = self.host.take().unwrap().wait().unwrap();
        assert!(ended.success(), "{ended:?}");
        self.run_host();
    }

    /// An act of the Owner at his side of the door; one held for his confirm is confirmed.
    fn owner(&self, verb: &str, args: Value) -> Value {
        let place: Value = serde_json::from_str(&self.place).unwrap();
        let params =
            json!({"verb": verb, "args": args, "place": place, "call": door::fresh_name()});
        let call = || door::ask(&self.door(), "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            let yes = json!({"ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce",
                "proof": "ConfirmByHand"});
            self.owner("checkin.answer", yes);
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30), "{verb}: {reply}");
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// An agent let in and given its own key, and no grant: the folder of its key.
    fn let_in_a_stranger(&self) -> PathBuf {
        let invite = json!({"kind": "Agent", "label": "stranger", "lasts": 86_400_000,
            "by_link": false, "asks_account": false});
        let invited = self.owner("people.invite", invite);
        let person = invited["person"].clone();
        self.owner(
            "people.accept",
            json!({"invitation": invited["invitation"]}),
        );
        let status = door::ask(&self.door(), "status", &json!({})).unwrap()["result"].take();
        let named = json!({"agent": person, "machine": status["machine"], "moved_from": null});
        self.owner("machine.name_agent", named);
        let folder = self.machine.folder().join("stranger");
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(status["vault"].clone()).unwrap(),
            serde_json::from_value(person).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        folder
    }

    /// One run of the port's program: `python3 -I -B`, the stage imported by its file path.
    fn port(&self, seat: Seat, mut request: Value) -> Value {
        let (side, key) = match seat {
            Seat::Owner => (self.door(), Value::Null),
            Seat::Stranger => (self.seats.clone(), json!(self.stranger)),
        };
        request["program"] = json!(self.program);
        request["place"] = json!(self.place);
        request["seat"] = key;
        request["feedback"] = json!(FEEDBACK);
        let mut child = Command::new("python3")
            .args(["-I", "-B", "-c", PORT])
            .env(door::DOOR_VAR, side)
            .env_remove("ONEIRON_AS")
            .env_remove("ONEIRON_SESSION")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = request.to_string();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// One call of the stage: its answer and the kinds it asked the port to commit.
    fn stage(&self, seat: Seat, context: &Value, op: &str, args: &Value) -> (Value, Vec<String>) {
        let out = self.port(seat, json!({"op": op, "args": args, "context": context}));
        let reply = out["reply"].clone();
        for key in ["status", "reason", "outputs", "data"] {
            assert!(reply.get(key).is_some(), "{op}: {reply}");
        }
        let text = reply.to_string();
        for private in [RAW, "profile_weights", "assignment_rights", "factor"] {
            assert!(!text.contains(private), "{op} showed {private}: {text}");
        }
        (
            reply,
            serde_json::from_value(out["commits"].clone()).unwrap(),
        )
    }

    /// A read of the second caller, straight through the seats' side of the door.
    fn stranger_reads(&self, area: &Value) -> Output {
        let args = json!({"area": area, "path": "store.json"}).to_string();
        output_of(
            Command::new(&self.program)
                .arg("--as")
                .arg(&self.stranger)
                .args([
                    "call",
                    "workspace.folder.read",
                    "--place",
                    &self.place,
                    &args,
                ])
                .env(door::DOOR_VAR, &self.seats)
                .env_remove("ONEIRON_AS")
                .env_remove("ONEIRON_SESSION"),
        )
    }

    /// The Owner's own write of a document through the same port (the store as `index.export`
    /// hands it over).
    fn put(&self, kind: &str, handle: &Value, data: Value) -> Value {
        let request = json!({"op": "port.commit", "kind": kind, "handle": handle, "data": data,
            "context": null});
        let reply = self.port(Seat::Owner, request)["reply"].take();
        assert_eq!(reply["status"], "done", "{reply}");
        json!({"ref": reply["ref"], "rev": reply["rev"]})
    }

    /// The document as the vault holds it now, read by the Owner through the port.
    fn held(&self, kind: &str, handle: &Value) -> Value {
        let request = json!({"op": "port.read", "kind": kind, "handle": handle, "context": null});
        let reply = self.port(Seat::Owner, request)["reply"].take();
        assert_eq!(reply["status"], "done", "{reply}");
        reply
    }
}

fn context(principal: &str, now: u64) -> Value {
    json!({"vault": "vault-jg", "place": "place-jobs", "room": "room-owner", "lead": "lead",
        "principal": principal, "route": "interactive", "rights": RIGHTS, "paused": false,
        "now_ms": now, "stop_revision": "stop-1", "limits": {}, "policy_revision": "policy-1",
        "event_id": format!("event-{principal}-{now}")})
}

fn with(mut context: Value, field: &str, value: Value) -> Value {
    context[field] = value;
    context
}

fn args(now: u64, inputs: &Value, body: Value) -> Value {
    json!({"day": "2026-12-19", "mode": "interactive", "cutoff_ms": now, "inputs": inputs,
        "body": body})
}

/// Done, with the one commit (or none) the operation owes.
fn done(reply: &(Value, Vec<String>), commits: &[&str]) -> Value {
    assert_eq!(reply.0["status"], "done", "{}", reply.0);
    assert_eq!(reply.1, commits, "{}", reply.0);
    reply.0.clone()
}

/// Not done: nothing written, nothing shown, no handle given out.
fn denied(reply: &(Value, Vec<String>), statuses: &[&str]) {
    let status = reply.0["status"].as_str().unwrap();
    assert!(statuses.contains(&status), "{}", reply.0);
    assert!(reply.1.is_empty(), "{:?}", reply.1);
    assert_eq!(reply.0["data"], Value::Null, "{}", reply.0);
    assert_eq!(reply.0["outputs"], json!({}), "{}", reply.0);
}

fn keys_of(reply: &Value) -> Vec<&str> {
    let rows = reply["data"]["rows"].as_array().unwrap();
    rows.iter()
        .map(|row| row["key"].as_str().unwrap())
        .collect()
}

fn job(source: &str, title: &str, company: &str, remote: Value, rate: Value, kind: &str) -> Value {
    json!({"source": source, "title": title, "company": company, "posted_ms": T0,
        "text": format!("{title} at {company}"), "remote": remote, "rate": rate, "type": kind})
}

fn store_row(key: &str, cluster: &str, rank: Value, seen: (u64, u64), fields: Value) -> Value {
    let company = fields["company"].as_str().unwrap().to_lowercase();
    json!({"key": key, "row_id": format!("row-{key}"), "cluster": cluster,
        "first_ms": T0 + seen.0, "changed_ms": T0 + seen.1, "open": true, "checked": "open",
        "company_id": format!("co-{company}"), "rank": rank, "new": rank.is_null(),
        "href": format!("https://jobs.example/{key}"), "fields": fields,
        "readings": [{"reading": "fit", "of": key}], "raw": RAW,
        "profile_weights": {"factor": 0.25, "remote": 2}, "assignment_rights": ["ResidentA"]})
}

/// Seven rows in five clusters, two of them off-profile (no rank): c-a's best-ranked row is k-a2
/// though k-a1 is newer; c-c's two rows rank alike and the newer, k-c2, stands for it. A row:
/// key, cluster, rank, first and last seen after T0, source, title, company, remote, rate, type.
fn store() -> Value {
    let table = json!([
        [
            "k-a1",
            "c-a",
            2,
            1000,
            9000,
            "green",
            "Rust engineer",
            "Acme",
            true,
            900000,
            "contract"
        ],
        [
            "k-a2",
            "c-a",
            1,
            1500,
            5000,
            "green",
            "Rust engineer",
            "Acme",
            true,
            900000,
            "contract"
        ],
        [
            "k-b",
            "c-b",
            null,
            2000,
            8000,
            "indeed",
            "Data analyst",
            "Beta",
            false,
            500000,
            "perm"
        ],
        [
            "k-c1",
            "c-c",
            3,
            3000,
            7000,
            "green",
            "Platform engineer",
            "Acme",
            true,
            700000,
            "contract"
        ],
        [
            "k-c2",
            "c-c",
            3,
            3500,
            7500,
            "green",
            "Platform engineer",
            "Acme",
            true,
            700000,
            "contract"
        ],
        [
            "k-d",
            "c-d",
            null,
            4000,
            6000,
            "linkedin",
            "Product designer",
            "Gamma",
            null,
            null,
            "gig"
        ],
        [
            "k-e", "c-e", 5, 4500, 6500, "green", "Rust SRE", "Delta", false, 800000, "contract"
        ],
    ]);
    let rows: Vec<Value> = table
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let text = |i: usize| row[i].as_str().unwrap();
            let seen = (row[3].as_u64().unwrap(), row[4].as_u64().unwrap());
            let fields = job(
                text(5),
                text(6),
                text(7),
                row[8].clone(),
                row[9].clone(),
                text(10),
            );
            store_row(text(0), text(1), row[2].clone(), seen, fields)
        })
        .collect();
    json!({"rows": rows})
}

fn read_store(home: &Home, who: &Value, inputs: &Value, body: Value) -> Value {
    done(
        &home.stage(Seat::Owner, who, "store-read", &args(T0, inputs, body)),
        &[],
    )
}

#[test]
fn store_read_searches_the_whole_store_one_row_per_cluster_and_refuses_stale_pages() {
    let home = Home::start();
    let handle = home.put("store", &Value::Null, store());
    let inputs = json!({"store": handle});
    let member_a = context("ResidentA", T0);
    let listed = read_store(&home, &member_a, &inputs, json!({}));
    assert_eq!(keys_of(&listed), ["k-b", "k-c2", "k-e", "k-d", "k-a2"]);
    assert_eq!(listed["data"]["next_cursor"], Value::Null);
    let shown = &listed["data"]["rows"][0];
    assert_eq!(
        shown["rank"],
        Value::Null,
        "an off-profile row is in the whole store"
    );
    assert_eq!(shown["fields"]["title"], "Data analyst");
    assert_eq!(shown.get("raw"), None);
    let by_rate = read_store(&home, &member_a, &inputs, json!({"sort": "rate"}));
    assert_eq!(keys_of(&by_rate), ["k-a2", "k-e", "k-c2", "k-b", "k-d"]);
    let filters = [
        (json!({"source": "GREEN"}), vec!["k-c2", "k-e", "k-a2"]),
        (json!({"company": "acme"}), vec!["k-c2", "k-a2"]),
        (json!({"company": "co-acme"}), vec!["k-c2", "k-a2"]),
        (json!({"text": "rust"}), vec!["k-e", "k-a2"]),
        (json!({"remote": true}), vec!["k-c2", "k-a2"]),
        (json!({"rate": 750_000}), vec!["k-e", "k-a2"]),
        (json!({"type": "Contract"}), vec!["k-c2", "k-e", "k-a2"]),
        // Filters come first: k-a2 last changed before the start, so k-a1 stands for c-a.
        (
            json!({"since_ms": T0 + 6_200}),
            vec!["k-a1", "k-b", "k-c2", "k-e"],
        ),
        (json!({"until_ms": T0 + 2_500}), vec!["k-b", "k-a2"]),
        (
            json!({"source": "green", "remote": true, "rate": 750_000}),
            vec!["k-a2"],
        ),
        (
            json!({"type": "contract", "sort": "rate"}),
            vec!["k-a2", "k-e", "k-c2"],
        ),
        (json!({"id": "k-a1"}), vec!["k-a1"]),
        (json!({"id": "row-k-d"}), vec!["k-d"]),
    ];
    for (body, expected) in filters {
        let found = read_store(&home, &member_a, &inputs, body.clone());
        assert_eq!(keys_of(&found), expected, "{body}");
    }
    only_duet_members_read_the_store(&home, &inputs);
    pages_are_bound_to_the_store_and_the_scope(&home, &handle);
}

fn pages_are_bound_to_the_store_and_the_scope(home: &Home, handle: &Value) {
    let inputs = json!({"store": handle});
    let member_b = context("ResidentB", T0);
    let first = read_store(home, &member_b, &inputs, json!({"limit": 2}));
    assert_eq!(keys_of(&first), ["k-b", "k-c2"]);
    let cursor = first["data"]["next_cursor"].clone();
    assert!(!cursor.is_null());
    let next = json!({"limit": 2, "cursor": cursor});
    let second = read_store(home, &member_b, &inputs, next.clone());
    assert_eq!(keys_of(&second), ["k-e", "k-d"]);
    let last = json!({"limit": 2, "cursor": second["data"]["next_cursor"]});
    let last = read_store(home, &member_b, &inputs, last);
    assert_eq!(keys_of(&last), ["k-a2"]);
    assert_eq!(last["data"]["next_cursor"], Value::Null);
    // An offset or a path of the client is no paging authority.
    let offset = read_store(home, &member_b, &inputs, json!({"limit": 2, "offset": 2}));
    assert_eq!(keys_of(&offset), ["k-b", "k-c2"]);
    let path = read_store(
        home,
        &member_b,
        &inputs,
        json!({"limit": 2, "path": "/etc/passwd"}),
    );
    assert_eq!(keys_of(&path), ["k-b", "k-c2"]);
    assert!(!path.to_string().contains("/etc/passwd"));
    let stale = |who: &Value, inputs: &Value, body: &Value, statuses: &[&str]| {
        let reply = home.stage(
            Seat::Owner,
            who,
            "store-read",
            &args(T0, inputs, body.clone()),
        );
        denied(&reply, statuses);
    };
    // The scope changed: another principal, or the same one under another policy revision.
    stale(
        &context("ResidentA", T0),
        &inputs,
        &next,
        &["conflict", "refused"],
    );
    let moved = with(member_b.clone(), "policy_revision", json!("policy-2"));
    stale(&moved, &inputs, &next, &["conflict", "refused"]);
    let mut forged = next.clone();
    forged["cursor"] = json!(format!("{}x", cursor.as_str().unwrap()));
    stale(&member_b, &inputs, &forged, &["refused", "conflict"]);
    stale(
        &member_b,
        &inputs,
        &json!({"limit": 3, "cursor": cursor}),
        &["refused"],
    );
    // The store moved on: a new revision under the same handle, and the old pin.
    let mut changed = store();
    changed["rows"][0]["changed_ms"] = json!(T0 + 9_500);
    let newer = home.put("store", handle, changed);
    assert_ne!(newer["rev"], handle["rev"]);
    stale(
        &member_b,
        &json!({"store": newer}),
        &next,
        &["conflict", "refused"],
    );
    stale(&member_b, &inputs, &json!({"limit": 2}), &["conflict"]);
    let fresh = read_store(
        home,
        &member_b,
        &json!({"store": newer}),
        json!({"limit": 2}),
    );
    assert_eq!(keys_of(&fresh), ["k-b", "k-c2"]);
}

fn only_duet_members_read_the_store(home: &Home, inputs: &Value) {
    let ask = |seat: Seat, who: &Value, body: Value| {
        let reply = home.stage(seat, who, "store-read", &args(T0, inputs, body));
        denied(&reply, &["refused", "held"]);
    };
    let member_a = context("ResidentA", T0);
    let others = ["Ren", "lead", "coordinator", "residenta"].map(|who| context(who, T0));
    let unfit = [
        with(member_a.clone(), "route", json!("")),
        with(member_a.clone(), "rights", json!([])),
        with(member_a.clone(), "rights", json!(["vote", "votes"])),
        with(member_a.clone(), "paused", json!(true)),
    ];
    for who in others.iter().chain(&unfit) {
        ask(Seat::Owner, who, json!({}));
    }
    ask(
        Seat::Owner,
        &context("Ren", T0),
        json!({"principal": "ResidentA"}),
    );
    ask(Seat::Owner, &member_a, json!({"unknown": 1}));
    // The vault itself refuses its second caller, proved by its own key, the store: no Grant
    // gives it the read. Through the port that is held or refused, never an empty store.
    let read = home.stranger_reads(&inputs["store"]["ref"]);
    assert!(!read.status.success(), "{read:?}");
    let refusal: Value = serde_json::from_slice(&read.stdout).unwrap();
    assert_eq!(refusal["data"]["word"], "grant.missing_power", "{refusal}");
    ask(Seat::Stranger, &member_a, json!({}));
    let mika = context("Mika", T0);
    let read = read_store(home, &mika, inputs, json!({"id": "k-b"}));
    assert_eq!(keys_of(&read), ["k-b"]);
}

/// The Owner's verdicts as `votes` shows them: (event, keys, level) newest first.
fn verdicts(home: &Home, now: u64, inputs: &Value) -> Vec<(String, Vec<String>, String)> {
    let reply = done(
        &home.stage(
            Seat::Owner,
            &context("ResidentA", now),
            "votes",
            &args(now, inputs, json!({})),
        ),
        &[],
    );
    let rows = reply["data"]["rows"].as_array().unwrap();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    rows.iter()
        .map(|row| {
            let mut keys: Vec<String> = row["keys"]
                .as_array()
                .map_or(vec![], |keys| keys.iter().map(text).collect());
            keys.sort();
            (text(&row["event_id"]), keys, text(&row["level"]))
        })
        .collect()
}

/// Filings of verdicts: the inputs carry the handle the last filing gave out.
struct Desk<'a> {
    home: &'a Home,
    inputs: Value,
}

impl Desk<'_> {
    fn file(&mut self, who: &Value, body: Value) -> (Value, Vec<String>) {
        let now = who["now_ms"].as_u64().unwrap();
        let reply = self
            .home
            .stage(Seat::Owner, who, "vote", &args(now, &self.inputs, body));
        if reply.0["status"] == "done" && !reply.0["outputs"]["votes"].is_null() {
            self.inputs["votes"] = reply.0["outputs"]["votes"].clone();
        }
        reply
    }

    fn filed(&mut self, who: &Value, body: Value) {
        let reply = self.file(who, body);
        done(&reply, &["votes"]);
        assert_eq!(reply.0["data"], Value::Null);
    }

    fn refused(&mut self, who: &Value, body: Value, statuses: &[&str]) {
        let before = self.home.held("votes", &self.inputs["votes"]);
        denied(&self.file(who, body), statuses);
        assert_eq!(
            self.home.held("votes", &self.inputs["votes"]),
            before,
            "nothing written"
        );
    }
}

fn event(who: &str, now: u64, id: &str) -> Value {
    with(context(who, now), "event_id", json!(id))
}

#[test]
fn six_way_verdicts_split_groups_keep_titles_apart_and_replay_once() {
    let home = Home::start();
    let store = home.put("store", &Value::Null, store());
    let mut desk = Desk {
        home: &home,
        inputs: json!({"store": store}),
    };
    let v0 = T0 + 10 * MINUTE;
    let keys = ["k-a1", "k-a2", "k-b", "k-c1", "k-c2", "k-d"];
    for (i, (level, key)) in LEVELS.iter().zip(keys).enumerate() {
        let who = if i % 2 == 0 { "ResidentA" } else { "Mika" };
        let words = format!("{level}, said the Owner");
        let body = json!({"level": level, "keys": [key], "words": words,
            "note": "relayed from the call"});
        desk.filed(
            &event(who, v0 + i as u64 * 1_000, &format!("six-{i}")),
            body,
        );
    }
    let six = verdicts(&home, v0 + 10_000, &desk.inputs);
    let expected: Vec<_> = (0..6)
        .rev()
        .map(|i| {
            (
                format!("six-{i}"),
                vec![keys[i].to_owned()],
                LEVELS[i].to_owned(),
            )
        })
        .collect();
    assert_eq!(six, expected);
    let reply = done(
        &home.stage(
            Seat::Owner,
            &context("ResidentB", v0 + 10_000),
            "votes",
            &args(v0, &desk.inputs, json!({})),
        ),
        &[],
    );
    let newest = &reply["data"]["rows"][0];
    assert_eq!(newest["actor"], "Mika");
    assert_eq!(newest["at_ms"], v0 + 5_000);
    assert_eq!(newest["words"], "undecided, said the Owner");
    assert_eq!(newest["note"], "relayed from the call");
    for level in ["interested", "rejected", "applied", "Yes", "maybe ", ""] {
        let body = json!({"level": level, "keys": ["k-e"]});
        desk.refused(
            &event("ResidentA", v0 + 20_000, "not-a-level"),
            body,
            &["refused"],
        );
    }
    groups_split_and_titles_stand_apart(&mut desk, v0 + HOUR);
    replays_change_nothing(&mut desk, v0 + 2 * HOUR);
    limits_and_identities_hold(&mut desk, v0 + 4 * HOUR);
}

fn groups_split_and_titles_stand_apart(desk: &mut Desk<'_>, at: u64) {
    let group = json!({"level": "maybe", "keys": ["k-e", "k-a1", "k-c1"]});
    desk.filed(&event("ResidentA", at, "group"), group);
    desk.filed(
        &event("ResidentB", at + 1_000, "reverse"),
        json!({"level": "no", "keys": ["k-a1"]}),
    );
    desk.filed(
        &event("ResidentA", at + 2_000, "title"),
        json!({"level": "yes", "title": "Rust engineer"}),
    );
    let now = verdicts(desk.home, at + 3_000, &desk.inputs);
    let row = |event: &str, keys: &[&str], level: &str| {
        (
            event.to_owned(),
            keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>(),
            level.to_owned(),
        )
    };
    assert_eq!(
        now,
        [
            row("title", &[], "yes"),
            row("reverse", &["k-a1"], "no"),
            row("group", &["k-c1", "k-e"], "maybe"),
            row("six-5", &["k-d"], "undecided"),
            row("six-4", &["k-c2"], "no"),
            row("six-2", &["k-b"], "maybe"),
            row("six-1", &["k-a2"], "high maybe"),
        ]
    );
}

fn replays_change_nothing(desk: &mut Desk<'_>, at: u64) {
    let before = verdicts(desk.home, at, &desk.inputs);
    let handle = desk.inputs["votes"].clone();
    let same = desk.file(
        &event("ResidentB", at, "reverse"),
        json!({"level": "no", "keys": ["k-a1"]}),
    );
    done(&same, &[]);
    assert_eq!(same.0["outputs"]["votes"], handle);
    let reordered = json!({"keys": ["k-c1", "k-a1", "k-e"], "level": "maybe"});
    done(&desk.file(&event("ResidentA", at, "group"), reordered), &[]);
    let changed = json!({"level": "yes", "keys": ["k-a1"]});
    desk.refused(
        &event("ResidentB", at, "reverse"),
        changed,
        &["conflict", "refused"],
    );
    let other = json!({"level": "no", "keys": ["k-a1"]});
    desk.refused(
        &event("ResidentA", at, "reverse"),
        other,
        &["conflict", "refused"],
    );
    // A retry that still carries the handle of the first revision: the same filing is done and
    // changes nothing; a new filing under that old pin conflicts.
    let mut old = desk.inputs.clone();
    old["votes"]["rev"] = json!("1");
    let again = json!({"level": "no", "keys": ["k-a1"]});
    let retry = (event("ResidentB", at, "reverse"), args(at, &old, again));
    let retry = desk.home.stage(Seat::Owner, &retry.0, "vote", &retry.1);
    assert_eq!(done(&retry, &[])["outputs"]["votes"], handle);
    let fresh = json!({"level": "no", "keys": ["k-a2"]});
    let stale = (event("ResidentA", at, "new-on-old"), args(at, &old, fresh));
    denied(
        &desk.home.stage(Seat::Owner, &stale.0, "vote", &stale.1),
        &["conflict"],
    );
    let unknown = json!({"level": "yes", "keys": ["k-a2", "k-nope"]});
    desk.refused(
        &event("ResidentA", at, "unknown-key"),
        unknown,
        &["refused"],
    );
    assert_eq!(verdicts(desk.home, at, &desk.inputs), before);
    assert_eq!(desk.inputs["votes"], handle);
}

fn limits_and_identities_hold(desk: &mut Desk<'_>, at: u64) {
    let limited =
        |who: &str, now: u64, id: &str, limits: Value| with(event(who, now, id), "limits", limits);
    let two = json!({"group_max": 2});
    desk.refused(
        &limited("ResidentA", at, "big", two.clone()),
        json!({"level": "no", "keys": ["k-b", "k-c2", "k-d"]}),
        &["refused", "held"],
    );
    desk.filed(
        &limited("ResidentA", at, "pair", two),
        json!({"level": "no", "keys": ["k-b", "k-c2"]}),
    );
    let minute = json!({"session_minute": 2, "relayer_hour": 4});
    desk.filed(
        &limited("ResidentA", at + 1_000, "m1", minute.clone()),
        json!({"level": "yes", "keys": ["k-e"]}),
    );
    desk.refused(
        &limited("ResidentA", at + 2_000, "m2", minute.clone()),
        json!({"level": "no", "keys": ["k-e"]}),
        &["held", "refused"],
    );
    desk.filed(
        &limited("ResidentA", at + MINUTE + 1_000, "m3", minute.clone()),
        json!({"level": "no", "keys": ["k-e"]}),
    );
    let elsewhere = |now: u64, id: &str| {
        with(
            limited("ResidentA", now, id, minute.clone()),
            "room",
            json!("room-call"),
        )
    };
    desk.filed(
        &elsewhere(at + MINUTE + 2_000, "r1"),
        json!({"level": "maybe", "keys": ["k-e"]}),
    );
    desk.refused(
        &elsewhere(at + MINUTE + 3_000, "r2"),
        json!({"level": "yes", "keys": ["k-e"]}),
        &["held", "refused"],
    );
    desk.filed(
        &limited("ResidentB", at + MINUTE + 3_000, "s1", minute),
        json!({"level": "yes", "keys": ["k-e"]}),
    );
    let body = json!({"level": "no", "keys": ["k-a2"]});
    for who in ["Ren", "lead", "coordinator"] {
        desk.refused(
            &event(who, at + 2 * HOUR, "wrong"),
            body.clone(),
            &["refused", "held"],
        );
    }
    let member_a = event("ResidentA", at + 2 * HOUR, "wrong");
    desk.refused(
        &member_a,
        json!({"level": "no", "keys": ["k-a2"], "actor": "Ren"}),
        &["refused"],
    );
    desk.refused(
        &with(member_a.clone(), "rights", json!(["votes"])),
        body.clone(),
        &["refused", "held"],
    );
    desk.refused(
        &with(member_a.clone(), "route", json!("")),
        body.clone(),
        &["refused", "held"],
    );
    // The vault refuses its second caller the verdicts: nothing is filed.
    let filing = args(at + 2 * HOUR, &desk.inputs, body.clone());
    let stranger = desk.home.stage(Seat::Stranger, &member_a, "vote", &filing);
    denied(&stranger, &["refused", "held"]);
    // A preview judges the filing in full and writes nothing.
    let preview = with(filing, "mode", json!("preview"));
    let shown = done(
        &desk.home.stage(Seat::Owner, &member_a, "vote", &preview),
        &[],
    );
    assert_eq!(shown["outputs"], json!({}));
    assert_eq!(shown["data"]["rows"][0]["event_id"], "wrong");
    assert_eq!(shown["data"]["rows"][0]["keys"], json!(["k-a2"]));
    let list = args(at, &desk.inputs, json!({}));
    let ren = desk
        .home
        .stage(Seat::Owner, &context("Ren", at), "votes", &list);
    denied(&ren, &["refused", "held"]);
    let lead = desk
        .home
        .stage(Seat::Owner, &context("lead", at), "votes", &list);
    let lead = done(&lead, &[]);
    assert_eq!(
        lead["data"]["rows"][0]["event_id"], "s1",
        "the desk, on its own grant"
    );
    let ungranted = with(context("lead", at), "rights", json!(["task-read"]));
    let ungranted = desk.home.stage(Seat::Owner, &ungranted, "votes", &list);
    denied(&ungranted, &["refused", "held"]);
}

/// The reminder list's documents: the handle the last change gave out.
struct List<'a> {
    home: &'a Home,
    inputs: Value,
}

impl List<'_> {
    fn change(&mut self, who: &str, now: u64, body: Value) -> (Value, Vec<String>) {
        let reply = self.home.stage(
            Seat::Owner,
            &context(who, now),
            "task-change",
            &args(now, &self.inputs, body),
        );
        if reply.0["status"] == "done" && !reply.0["outputs"]["tasks"].is_null() {
            self.inputs["tasks"] = reply.0["outputs"]["tasks"].clone();
        }
        reply
    }

    fn changed(&mut self, who: &str, now: u64, body: Value) {
        done(&self.change(who, now, body), &["tasks"]);
    }

    fn refused(&mut self, who: &str, now: u64, body: Value) {
        self.not_done(who, now, body, "refused");
    }

    fn conflicts(&mut self, who: &str, now: u64, body: Value) {
        self.not_done(who, now, body, "conflict");
    }

    fn not_done(&mut self, who: &str, now: u64, body: Value, status: &str) {
        let before = self.home.held("tasks", &self.inputs["tasks"]);
        denied(&self.change(who, now, body), &[status]);
        assert_eq!(
            self.home.held("tasks", &self.inputs["tasks"]),
            before,
            "nothing written"
        );
    }

    fn read(&self, who: &str, now: u64) -> Value {
        let reply = self.home.stage(
            Seat::Owner,
            &context(who, now),
            "task-read",
            &args(now, &self.inputs, json!({})),
        );
        let data = done(&reply, &[])["data"].take();
        for hidden in ["state", "raw", "history", "items"] {
            assert_eq!(data.get(hidden), None);
        }
        data
    }
}

fn ids(data: &Value) -> Vec<&str> {
    data["open"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["id"].as_str().unwrap())
        .collect()
}

#[test]
fn reminders_order_by_tokyo_due_times_show_recent_closed_titles_and_survive_a_cold_reopen() {
    let mut home = Home::start();
    let mut list = List {
        home: &home,
        inputs: json!({}),
    };
    let late = json!({"verb": "add", "id": "t-late", "title": "Send the signed contract",
        "due": "2026-12-21"});
    list.changed("lead", T0, late);
    list.changed(
        "coordinator",
        T0 + 1_000,
        json!({"verb": "add", "id": "t-free", "title": "Ask about the visa letter"}),
    );
    list.changed(
        "lead",
        T0 + 2_000,
        json!({"verb": "add", "id": "t-soon", "title": "Call the recruiter", "due": "2026-12-20"}),
    );
    let same = json!({"verb": "add", "id": "t-same", "title": "Prepare the portfolio",
        "due": "2026-12-20"});
    list.changed("lead", T0 + 3_000, same);
    let open = list.read("ResidentA", T0 + 4_000);
    assert_eq!(ids(&open), ["t-soon", "t-same", "t-late", "t-free"]);
    assert_eq!(
        open["open"][0],
        json!({"id": "t-soon", "title": "Call the recruiter", "added_ms": T0 + 2_000,
            "due_ms": DUE_20TH})
    );
    assert_eq!(open["open"][2]["due_ms"], DUE_21ST);
    assert_eq!(open["open"][3]["due_ms"], Value::Null);
    // T0 is 12:00 on the 19th in Tokyo: 23:59 on the 20th is one minute before the 21st.
    assert_eq!(DUE_20TH + MINUTE, T0 + 36 * HOUR);
    assert_eq!(DUE_21ST, DUE_20TH + DAY);
    assert_eq!(list.read("Mika", T0 + 4_000), open);
    assert_eq!(list.read("coordinator", T0 + 4_000), open);
    let listed = list.change("lead", T0 + 4_000, json!({"verb": "list"}));
    assert_eq!(done(&listed, &[])["data"], open);
    let drop = json!({"verb": "drop", "id": "t-soon"});
    let preview = with(
        args(T0 + 4_000, &list.inputs, drop),
        "mode",
        json!("preview"),
    );
    let lead = context("lead", T0 + 4_000);
    let shown = done(
        &home.stage(Seat::Owner, &lead, "task-change", &preview),
        &[],
    );
    assert_eq!(shown["outputs"], json!({}));
    assert_eq!(ids(&shown["data"]), ["t-same", "t-late", "t-free"]);
    assert_eq!(
        list.read("ResidentA", T0 + 4_000),
        open,
        "a preview writes nothing"
    );
    only_the_lead_and_the_coordinator_change_reminders(&mut list, T0 + 5_000);
    let again = json!({"verb": "edit", "id": "t-free", "due": "2026-12-20",
        "title": "Ask about the visa letter again"});
    list.changed("coordinator", T0 + 6_000, again);
    let edited = list.read("ResidentA", T0 + 7_000);
    assert_eq!(
        ids(&edited),
        ["t-free", "t-soon", "t-same", "t-late"],
        "one due time: the earlier added first"
    );
    list.changed("lead", T0 + HOUR, json!({"verb": "done", "id": "t-soon"}));
    list.changed(
        "lead",
        T0 + 2 * HOUR,
        json!({"verb": "drop", "id": "t-free"}),
    );
    let closed = list.read("ResidentB", T0 + 2 * HOUR);
    assert_eq!(ids(&closed), ["t-same", "t-late"]);
    assert_eq!(
        closed["closed"],
        json!([
            {"title": "Ask about the visa letter again", "closed": "drop",
                "closed_ms": T0 + 2 * HOUR},
            {"title": "Call the recruiter", "closed": "done", "closed_ms": T0 + HOUR},
        ])
    );
    list.conflicts(
        "lead",
        T0 + 3 * HOUR,
        json!({"verb": "done", "id": "t-soon"}),
    );
    let week = T0 + 8 * DAY;
    list.changed("lead", week, json!({"verb": "done", "id": "t-late"}));
    let recent = list.read("ResidentA", week + MINUTE);
    assert_eq!(ids(&recent), ["t-same"]);
    assert_eq!(
        recent["closed"],
        json!([{"title": "Send the signed contract", "closed": "done", "closed_ms": week}])
    );
    assert_eq!(
        recent["stale"], false,
        "60 s after the last change is not stale yet"
    );
    let stale = list.read("ResidentA", week + MINUTE + 1);
    assert_eq!(stale["stale"], true);
    assert_eq!(
        list.read("ResidentA", week - 5_000)["stale"],
        false,
        "a state time ahead of the clock is not stale"
    );
    let inputs = list.inputs.clone();
    home.reopen();
    let list = List {
        home: &home,
        inputs,
    };
    assert_eq!(
        list.read("ResidentA", week + MINUTE + 1),
        stale,
        "the reminders after a cold reopen"
    );
    denied(
        &home.stage(
            Seat::Owner,
            &context("Ren", week),
            "task-read",
            &args(week, &list.inputs, json!({})),
        ),
        &["refused", "held"],
    );
}

fn only_the_lead_and_the_coordinator_change_reminders(list: &mut List<'_>, at: u64) {
    let add = json!({"verb": "add", "id": "t-mine", "title": "Mine"});
    for who in ["ResidentA", "Mika", "ResidentB", "Ren"] {
        list.refused(who, at, add.clone());
    }
    for guarded in [
        "pay",
        "salary",
        "compensation",
        "rate",
        "private",
        "raw",
        "secret",
    ] {
        let mut edit = json!({"verb": "edit", "id": "t-late", "title": "Send the signed contract"});
        edit[guarded] = json!(600_000);
        list.refused("lead", at, edit);
        let mut new = add.clone();
        new[guarded] = json!("yes");
        list.refused("coordinator", at, new);
    }
    for due in ["2026-02-30", "2026-12-20T10:00:00+09:00", "20 Dec"] {
        list.refused(
            "lead",
            at,
            json!({"verb": "add", "id": "t-bad", "title": "Bad", "due": due}),
        );
    }
    list.conflicts(
        "lead",
        at,
        json!({"verb": "add", "id": "t-late", "title": "Again"}),
    );
    list.refused(
        "lead",
        at,
        json!({"verb": "edit", "id": "t-none", "title": "None"}),
    );
    list.refused("lead", at, json!({"verb": "archive", "id": "t-late"}));
    let reply = list.home.stage(
        Seat::Owner,
        &with(context("lead", at), "rights", json!(["task-read"])),
        "task-change",
        &args(at, &list.inputs, add),
    );
    denied(&reply, &["refused"]);
}
