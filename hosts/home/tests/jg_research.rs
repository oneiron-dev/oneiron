//! The two inboxes are separate places in a real vault. No Talk pack or outside account.
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
    pins: Value,
    inputs: Value,
    hold: bool,
    uncertain: bool,
    broken: bool,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

fn serve(program: &Path, machine: &Machine, seats: &Path) -> Child {
    let mut host = Command::new(program)
        .arg("run")
        .arg(machine.data())
        .arg(machine.keys())
        .arg("--seats")
        .arg(seats)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let owner = door::door_in(&machine.keys());
    while UnixStream::connect(seats).is_err() || UnixStream::connect(&owner).is_err() {
        assert!(host.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(20));
    }
    host
}

// The adapter lives here, not in the stage. Only the five capability calls
// cross this pipe; neither the seat keys nor a vault path go to Python.
const DRIVER: &str = r#"
import json, runpy
run = runpy.run_path('tools/house/jobs_grants/research.py')['run']
frame = json.loads(input())

def ask(*args):
    print(json.dumps(args), flush=True)
    reply = json.loads(input())
    if reply == 'broken':
        raise RuntimeError('the port broke its promise')
    return reply

class Port:
    def context(self):
        return frame['context']
    def read(self, kind, ref):
        return ask('read', kind, ref)
    def commit(self, kind, ref, expected_rev, data):
        return ask('commit', kind, ref, expected_rev, data)
    def lookup(self, kind, event_id):
        return ask('lookup', kind, event_id)
    def handoff(self, kind, event_id, binding):
        return ask('handoff', kind, event_id, binding)

print(json.dumps(['reply', run(frame['op'], frame['args'], Port())], allow_nan=False))
"#;

fn document_ref(kind: &str) -> String {
    format!("research/{kind}")
}

fn snapshot() -> Value {
    let mut rows = vec![];
    for (key, rank, company) in [
        ("b", 1, "bee"),
        ("a", 1, "ace"),
        ("d", 4, "independent"),
        ("c", 2, "cab"),
        ("e", 3, "ace"),
        ("PRIVATE", 0, "ace"),
    ] {
        rows.push(json!({
            "key": key,
            "row_id": format!("row-{key}"),
            "rank": rank,
            "open": true,
            "new": true,
            "hidden": key == "PRIVATE",
            "company_id": company,
            "href": format!("https://{key}.test"),
            "fields": {},
            "missing": ["remote"],
            "not_found": [],
            "readings": []
        }));
    }
    rows[3]["href"] = Value::Null;
    rows[4]["readings"] = json!(["already filed"]);
    json!({
        "rows": rows,
        "companies": [
            {"company_id": "bee", "rank": 1, "href": "https://bee.test"},
            {"company_id": "ace", "rank": 1, "href": "https://ace.test"},
            {"company_id": "cab", "rank": 2, "href": "https://cab.test"},
            {"company_id": "independent", "rank": 0, "href": "https://skip.test"}
        ]
    })
}

impl Home {
    fn start() -> Self {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "owner-a"]),
        );
        assert!(made.status.success());
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = serve(&program, &machine, &seats);
        for pack in ["notes", "tasks"] {
            let installed = output_of(
                Command::new(&program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        let status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        let place: Value = serde_json::from_str(&door::new_world_place()).unwrap();
        let pins = json!({
            "vault": status["vault"],
            "places": {
                "mika": serde_json::from_str::<Value>(&door::new_world_place()).unwrap(),
                "sora": serde_json::from_str::<Value>(&door::new_world_place()).unwrap()
            }
        });
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place,
            status,
            pins,
            inputs: json!({}),
            hold: false,
            uncertain: false,
            broken: false,
        };
        for name in ["lead-a", "mika", "sora", "ren"] {
            home.pins["people"][name] = home.enrol(name);
        }
        for who in ["mika", "sora"] {
            home.grant(who, who);
            home.grant("lead-a", who);
        }
        home.inputs["snapshot"] = home.store("snapshot", &snapshot());
        home
    }

    fn reopen(&mut self) {
        let owner = door::door_in(&self.machine.keys());
        door::ask(&owner, "stop", &json!({})).unwrap();
        assert!(self.host.wait().unwrap().success());
        self.host = serve(&self.program, &self.machine, &self.seats);
        let status = door::ask(&owner, "status", &json!({})).unwrap();
        assert_eq!(status["result"]["vault"], self.pins["vault"]);
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({
            "verb": verb,
            "args": args,
            "place": self.place,
            "call": format!("{verb} {:?}", Instant::now())
        });
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.owner(
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand"
                }),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn enrol(&self, label: &str) -> Value {
        let invite = self.owner(
            "people.invite",
            json!({
                "kind": "Agent",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false
            }),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation": invite["invitation"]}));
        self.owner(
            "machine.name_agent",
            json!({
                "agent": id,
                "machine": self.status["machine"],
                "moved_from": null
            }),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        id
    }

    fn grant(&self, name: &str, inbox: &str) {
        self.owner(
            "grant.give_role",
            json!({
                "holder": {"kind": "Person", "id": self.pins["people"][name]},
                "role": "member",
                "reach": {"At": self.pins["places"][inbox]}
            }),
        );
    }

    fn revoke(&self, name: &str, inbox: &str) {
        let grants = self.owner("grant.show", Value::Null);
        let member = grants["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| {
                g[0]["holder"]["id"] == self.pins["people"][name]
                    && g[0]["reach"]["At"] == self.pins["places"][inbox]
                    && g[0]["role"] == "member"
                    && g[1] == "Standing"
            })
            .unwrap();
        self.owner("grant.take_back", json!({"grant": member[0]["id"]}));
    }

    fn seat(&self, name: &str, inbox: &str, verb: &str, args: Value) -> Value {
        let place = &self.pins["places"][inbox];
        let params = json!({"verb": verb, "args": args, "place": place});
        let key = OwnKey::open(&self.machine.folder().join(name)).unwrap();
        let (mut reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        let answer = &mut reply["result"];
        assert_eq!(answer["answer"], "done", "{verb}: {answer}");
        let receipt = &answer["receipt"];
        assert_eq!(receipt["place"], *place);
        assert_eq!(receipt["actor"]["id"], self.pins["people"][name]);
        assert_eq!(receipt["actor"], receipt["for_whom"]);
        answer["output"].take()
    }

    // Private stage documents live outside both inboxes. Each revision is a
    // sealed note; read the latest from the vault, not from the caller's pins.
    fn store(&self, kind: &str, data: &Value) -> Value {
        let made = self.owner(
            "notes.create",
            json!({
                "kind": "research",
                "title": kind,
                "text": data.to_string(),
                "tags": [kind],
                "about": [],
                "overrides": {"extraction": "disabled"},
                "source": "Observed",
                "written_from": [],
                "origin": null
            }),
        );
        let sealed = self.owner("notes.seal", json!({"note": made["note"]}));
        assert_eq!(sealed["status"], "Sealed");
        json!({"ref": document_ref(kind), "rev": sealed["note"]})
    }

    fn head(&self, kind: &str) -> Value {
        let list = self.owner("notes.list", json!({"kind": "research", "tag": kind}));
        list.as_array()
            .unwrap()
            .iter()
            .find(|n| n["status"] == "Sealed")
            .map(|n| n["note"].clone())
            .unwrap_or(Value::Null)
    }

    fn read(&self, kind: &str) -> Value {
        let rev = self.head(kind);
        let note = self.owner("notes.brief.view", json!({"note": rev}));
        assert_eq!(note["note"]["title"], kind);
        let data: Value = serde_json::from_str(note["text"].as_str().unwrap()).unwrap();
        json!({"ref": document_ref(kind), "rev": rev, "data": data})
    }

    fn rows(&self, kind: &str) -> Value {
        self.read(kind)["data"]["rows"].take()
    }

    fn tasks(&self, who: &str) -> Vec<Value> {
        let page = self.seat(
            "lead-a",
            who,
            "tasks.list",
            json!({"count": 0, "live_only": false}),
        );
        assert_eq!(page["more"], false);
        assert_eq!(page["unreadable"], 0);
        page["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t[1].clone())
            .collect()
    }

    fn lookup(&self, event: &Value) -> Value {
        for who in ["mika", "sora"] {
            if let Some(t) = self.tasks(who).iter().find(|t| t["line"] == *event) {
                let task = self.seat("lead-a", who, "tasks.get", json!({"task": t["task"]}));
                assert_eq!(task["assignee"], self.pins["people"][who]);
                let sender = ["lead-a", "ren"]
                    .into_iter()
                    .find(|s| self.pins["people"][*s] == task["owner"])
                    .unwrap();
                let words = task["brief"]["objective"].as_str().unwrap();
                let binding: Value = serde_json::from_str(words).unwrap();
                let state = match task["state"].as_str().unwrap() {
                    "Assigned" => "waiting",
                    "Done" => "completed",
                    "Cancelled" => "cancelled",
                    _ => panic!("{task}"),
                };
                return json!({
                    "status": "done",
                    "event_id": event,
                    "receipt": event,
                    "ref": task["task"],
                    "sender": sender,
                    "kind": "assign",
                    "binding": binding,
                    "state": state
                });
            }
        }
        json!({"status": "unknown"})
    }

    fn accept(&self, sender: &str, event: &Value, binding: &Value) -> Value {
        let who = binding["assistant"].as_str().unwrap();
        let task = self.seat(
            sender,
            who,
            "tasks.create",
            json!({
                "line": event,
                "role": "Task",
                "assignee": self.pins["people"][who],
                "brief": {
                    "intent": "research",
                    "objective": binding.to_string(),
                    "limits": [],
                    "read_first": [],
                    "done_means": [],
                    "ask_when": []
                },
                "waits_on": [],
                "watch": false,
                "caller_key": event.as_str().unwrap().as_bytes()
            }),
        );
        json!({"status": "done", "receipt": event, "ref": task["task"]})
    }

    fn handoff(&self, actor: &str, kind: &str, event: &Value, binding: &Value) -> Value {
        if kind == "cancel" {
            let prior = self.lookup(&binding["target"]);
            assert_eq!(prior["sender"], actor);
            assert_eq!(prior["state"], "waiting");
            let who = prior["binding"]["assistant"].as_str().unwrap();
            if self.hold && prior["binding"]["kind"] == "pages" && who == "sora" {
                return json!({"status": "held", "receipt": null, "ref": null});
            }
            let cancelled = self.seat(
                actor,
                who,
                "tasks.cancel",
                json!({"task": prior["ref"], "text": "Replaced by today's queue"}),
            );
            assert_eq!(cancelled["state"], "Cancelled");
            return json!({"status": "done", "receipt": event, "ref": prior["ref"]});
        }
        assert_eq!(kind, "assign");
        assert!(
            !binding["items"].as_array().unwrap().is_empty(),
            "empty assign handoff: {binding}"
        );
        if self.hold && binding["kind"] == "pages" && binding["assistant"] == "sora" {
            return json!({"status": "held", "receipt": null, "ref": null});
        }
        assert_eq!(self.lookup(event)["status"], "unknown", "duplicate send");
        let accepted = self.accept(actor, event, binding);
        if self.uncertain {
            return json!({"status": "held", "receipt": null, "ref": accepted["ref"]});
        }
        accepted
    }

    fn answer(&self, actor: &str, request: &Value) -> Value {
        if self.broken {
            return json!("broken");
        }
        let kind = request[1].as_str().unwrap();
        match request[0].as_str().unwrap() {
            "read" => {
                assert_eq!(request[2], self.inputs[kind]["ref"]);
                assert_eq!(request[2], document_ref(kind));
                self.read(kind)
            }
            "commit" => {
                let rev = self.head(kind);
                if request[3] != rev {
                    return json!({"status": "conflict"});
                }
                assert_eq!(
                    request[2],
                    if rev.is_null() {
                        Value::Null
                    } else {
                        json!(document_ref(kind))
                    }
                );
                self.store(kind, &request[4])
            }
            "lookup" => {
                assert_eq!(kind, "assign");
                self.lookup(&request[2])
            }
            "handoff" => {
                assert_eq!(actor, "lead-a");
                self.handoff(actor, kind, &request[2], &request[3])
            }
            _ => panic!("unexpected capability call: {request}"),
        }
    }

    fn stage(&self, frame: &Value) -> Value {
        let mut request = frame.clone();
        let actor = frame["context"]["principal"].as_str().unwrap();
        let inbox = if actor == "lead-a" { "mika" } else { actor };
        let vault = self.seat(actor, inbox, "vault.read", Value::Null);
        assert_eq!(vault["vault"], self.status["vault"]);
        request["context"]["vault"] = vault["vault"].clone();
        request["context"]["place"] = self.place["world"].clone();
        request["args"]["inputs"] = self.inputs.clone();
        let mut child = Command::new("python3")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "-B", "-c", DRIVER])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        writeln!(input, "{request}").unwrap();
        let mut events = std::collections::HashSet::new();
        while let Some(Ok(line)) = lines.next() {
            let msg: Value = serde_json::from_str(&line).unwrap();
            if request["args"]["mode"] == "preview"
                || matches!(frame["op"].as_str(), Some("snapshot-read" | "mine"))
            {
                assert_ne!(msg[0], "handoff");
                assert_ne!(msg[0], "commit");
            }
            if msg[0] == "handoff" {
                assert!(events.insert(msg[2].as_str().unwrap().to_owned()), "{msg}");
            }
            if msg[0] == "reply" {
                assert!(lines.next().is_none());
                let out = child.wait_with_output().unwrap();
                assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
                assert!(!msg[1].to_string().contains("PRIVATE"));
                return msg[1].clone();
            }
            writeln!(input, "{}", self.answer(actor, &msg)).unwrap();
        }
        panic!("{:?}", child.wait_with_output().unwrap());
    }

    fn apply(&mut self, frame: &Value, expected: &str) -> Value {
        let reply = self.stage(frame);
        assert_eq!(reply["status"], expected, "{frame}: {reply}");
        if matches!(frame["op"].as_str(), Some("assign" | "file"))
            && frame["args"]["mode"] != "preview"
        {
            assert_eq!(reply["data"], Value::Null);
        }
        for (kind, pin) in reply["outputs"].as_object().unwrap() {
            assert_eq!(pin["ref"], document_ref(kind));
            assert_eq!(pin["rev"], self.head(kind));
            self.inputs[kind] = pin.clone();
        }
        reply
    }

    fn done(&mut self, frame: &Value) -> Value {
        self.apply(frame, "done")
    }

    fn partial_deal(&mut self, frame: &Value) {
        let reply = self.apply(frame, "held");
        assert_eq!(
            reply,
            json!({
                "status": "held",
                "reason": "incomplete",
                "outputs": {"assignments": self.inputs["assignments"]},
                "data": null
            })
        );
    }

    fn preview(&self, frame: &Value) -> Value {
        let notes_before = self.owner("notes.list", json!({"kind": "research"}));
        let mika_before = self.tasks("mika");
        let sora_before = self.tasks("sora");
        let reply = self.stage(frame);
        assert_eq!(reply["status"], "done", "{frame}: {reply}");
        assert_eq!(reply["reason"], "ok");
        assert_eq!(reply["outputs"], json!({}));
        assert!(!reply["data"].is_null());
        assert_eq!(
            notes_before,
            self.owner("notes.list", json!({"kind": "research"}))
        );
        assert_eq!(mika_before, self.tasks("mika"));
        assert_eq!(sora_before, self.tasks("sora"));
        reply
    }

    fn refused(&self, frame: &Value) {
        let notes_before = self.owner("notes.list", json!({"kind": "research"}));
        let mika_before = self.tasks("mika");
        let sora_before = self.tasks("sora");
        assert_eq!(
            self.stage(frame),
            json!({
                "status": "refused",
                "reason": "not-authorized-or-invalid",
                "outputs": {},
                "data": null
            })
        );
        assert_eq!(
            notes_before,
            self.owner("notes.list", json!({"kind": "research"}))
        );
        assert_eq!(mika_before, self.tasks("mika"));
        assert_eq!(sora_before, self.tasks("sora"));
    }
}

fn request(actor: &str, op: &str, route: &str, event: &str, body: Value) -> Value {
    let mut rights = json!({
        (op): true,
        (route): true,
        "paused": false,
        "assistants": ["mika", "sora"]
    });
    if actor == "lead-a" {
        rights["coordinator"] = json!(true);
    }
    let mode = if op == "assign" {
        "daily"
    } else {
        "interactive"
    };
    json!({
        "op": op,
        "args": {"mode": mode, "cutoff_ms": 100, "day": "2026-12-17", "body": body},
        "context": {
            "principal": actor,
            "lead": "lead-a",
            "room": "jobs",
            "now_ms": 100,
            "route": {"kind": route, "from": actor, "to": actor},
            "rights": rights,
            "event_id": event,
            "stop_revision": "s1",
            "policy_revision": "p1",
            "limits": {
                "examples": 5,
                "pages": 15,
                "companies": 10,
                "finds": 100,
                "field_filings": 60,
                "company_filings": 40
            }
        }
    })
}

fn dispatch() -> Value {
    request("lead-a", "assign", "bus", "deal", json!({}))
}

fn mine(actor: &str) -> Value {
    request(actor, "mine", "status", "list", json!({}))
}

fn publish() -> Value {
    request("lead-a", "readings", "addressed", "publish", json!({}))
}

fn reading() -> Value {
    json!({
        "kind": "field",
        "key": "a",
        "field": "remote",
        "value": true,
        "evidence_ref": "https://a.test"
    })
}

fn opinion(who: &str, company: &str, href: &str, words: &str) -> Value {
    json!({
        "kind": "company",
        "company_id": company,
        "value": words,
        "author": who,
        "evidence_ref": href,
        "quote": "Remote first"
    })
}

fn find() -> Value {
    json!({
        "kind": "find",
        "source": "https://unreachable.invalid/offer",
        "score": 10,
        "fields": {"title": "Grant", "hourly": 25}
    })
}

#[test]
fn only_authorized_routes_see_the_filtered_snapshot() {
    let mut home = Home::start();
    let read = request("mika", "snapshot-read", "status", "read", json!({}));
    let reply = home.done(&read);
    assert_eq!(reply["outputs"], json!({}));
    let rows = reply["data"]["rows"].as_array().unwrap();
    let keys: Vec<_> = rows.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["a", "b", "c", "e", "d"]);
    for field in ["from", "to", "kind"] {
        let mut wrong = read.clone();
        wrong["context"]["route"][field] = json!("sora");
        home.refused(&wrong);
    }
    let mut paused = dispatch();
    paused["context"]["rights"]["paused"] = json!(true);
    home.refused(&paused);
    let mut paused_preview = paused.clone();
    paused_preview["args"]["mode"] = json!("preview");
    home.refused(&paused_preview);
    for right in ["assign", "bus", "paused", "assistants"] {
        let mut denied = dispatch();
        denied["context"]["rights"]
            .as_object_mut()
            .unwrap()
            .remove(right);
        home.refused(&denied);
    }
    let mut preview = dispatch();
    preview["args"]["mode"] = json!("preview");
    let dry = home.preview(&preview);
    assert_eq!(dry["data"]["rows"].as_array().unwrap().len(), 6);
    assert_eq!(dry["data"]["dispatches"].as_array().unwrap().len(), 6);
    assert_eq!(dry["data"]["cancellations"].as_array().unwrap().len(), 0);
    let mut no_readings_right = request("sora", "readings", "addressed", "log", json!({}));
    no_readings_right["context"]["rights"]
        .as_object_mut()
        .unwrap()
        .remove("readings");
    home.refused(&no_readings_right);
    home.refused(&request("sora", "unknown", "bus", "unknown", json!({})));
    home.refused(&request("sora", "store-read", "bus", "read", json!({})));
    // Non-coordinator with readings + route right succeeds without coordinator or lead role.
    let sora_readings = request("sora", "readings", "addressed", "log", json!({}));
    let published = home.done(&sora_readings);
    assert_eq!(published["outputs"].as_object().unwrap().len(), 2);
    home.inputs["snapshot"]["rev"] = json!("old");
    let answer = home.stage(&dispatch());
    assert_eq!(answer["status"], "conflict");
    assert_eq!(answer["outputs"], json!({}));
    assert!(answer["data"].is_null());
    assert!(home.tasks("mika").is_empty() && home.tasks("sora").is_empty());
    assert!(home.head("assignments").is_null());
    // A port that breaks its promise still gets one reply, and nothing is written.
    home.broken = true;
    for frame in [&read, &dispatch()] {
        assert_eq!(
            home.stage(frame),
            json!({"status": "held", "reason": "unavailable", "outputs": {}, "data": null})
        );
    }
    home.broken = false;
    assert!(home.tasks("mika").is_empty() && home.tasks("sora").is_empty());
    assert!(home.head("assignments").is_null());
}

#[test]
fn interactive_grants_require_membership_before_any_document_access() {
    let mut home = Home::start();
    home.done(&request("sora", "file", "bus", "one", find()));
    // Any attempted document access would turn a refusal into a port failure.
    home.broken = true;
    for mut frame in [
        mine("sora"),
        request("sora", "snapshot-read", "status", "read", json!({})),
        request("sora", "file", "bus", "two", find()),
    ] {
        frame["context"]["rights"]["assistants"] = json!(["mika"]);
        home.refused(&frame);
        frame["context"]["rights"]
            .as_object_mut()
            .unwrap()
            .remove("assistants");
        home.refused(&frame);
    }
}

#[test]
fn interactive_grants_do_not_require_dispatch_rights() {
    let mut home = Home::start();
    let mut send = request("sora", "file", "status", "absent", reading());
    send["context"]["rights"]["assistants"] = json!(["sora"]);
    send["args"]["body"]["key"] = json!("c");
    send["args"]["body"]["evidence_ref"] = Value::Null;
    home.refused(&send);
    send["args"]["body"]["value"] = json!("not_found");
    let mut wrong = send.clone();
    wrong["context"]["route"]["kind"] = json!("bus");
    home.refused(&wrong);
    home.done(&send);
    let mut read = request("sora", "snapshot-read", "bus", "read", json!({}));
    read["context"]["rights"]["assistants"] = json!(["sora"]);
    assert_eq!(home.done(&read)["data"]["rows"][0]["key"], "a");
    let mut export = request("sora", "readings", "addressed", "export", json!({}));
    export["context"]["rights"] = json!({"readings": true, "addressed": true, "paused": false});
    home.done(&export);
    let log = home.rows("readings");
    assert_eq!(log[0]["actor"], "sora");
    assert_eq!(log[0]["key"], "c");
    assert_eq!(log[0]["value"], "not_found");
    assert!(log[0]["evidence_ref"].is_null());
}

#[test]
fn initial_assign_runs_without_coordinator_and_replacement_requires_coordinator() {
    let mut home = Home::start();
    let mut initial = dispatch();
    initial["context"]["rights"]
        .as_object_mut()
        .unwrap()
        .remove("coordinator");
    home.done(&initial);
    let day1 = home.rows("assignments");
    assert_eq!(day1.as_array().unwrap().len(), 6);
    // Replacing waiting predecessors on a later day requires coordinator.
    let mut next_without_coord = initial.clone();
    next_without_coord["args"]["day"] = json!("2026-12-18");
    home.refused(&next_without_coord);
    let mut dry = next_without_coord.clone();
    dry["args"]["mode"] = json!("preview");
    let summary = home.preview(&dry);
    assert_eq!(
        summary["data"]["cancellations"].as_array().unwrap().len(),
        6
    );
    for i in 0..6 {
        assert_eq!(home.lookup(&day1[i]["event_id"])["state"], "waiting");
    }
    // With coordinator right, next-day renewal cancels waiting predecessors and replaces them.
    let mut next_with_coord = dispatch();
    next_with_coord["args"]["day"] = json!("2026-12-18");
    home.done(&next_with_coord);
    for i in 0..6 {
        assert_eq!(home.lookup(&day1[i]["event_id"])["state"], "cancelled");
    }
    assert_eq!(home.rows("assignments").as_array().unwrap().len(), 6);
}

#[test]
fn uncertain_handoff_holds_until_acceptance_can_be_reconciled() {
    let mut home = Home::start();
    let send = dispatch();
    home.uncertain = true;
    let held = home.apply(&send, "held");
    assert_eq!(held["outputs"], json!({}));
    assert!(home.head("assignments").is_null());
    let accepted = home.tasks("mika");
    assert_eq!(accepted.len(), 1);
    assert!(home.tasks("sora").is_empty());

    home.reopen();
    home.uncertain = false;
    home.done(&send);
    let jobs = home.rows("assignments");
    assert_eq!(jobs[0]["event_id"], accepted[0]["line"]);
    assert_eq!(jobs.as_array().unwrap().len(), 6);
    assert_eq!(home.tasks("mika").len(), 3);
    assert_eq!(home.tasks("sora").len(), 3);
}

#[test]
fn repair_a_partial_deal_after_one_page_was_filed() {
    let mut home = Home::start();
    let mut send = dispatch();
    send["context"]["limits"]["examples"] = json!(1);
    home.hold = true;
    home.partial_deal(&send);
    let partial = home.rows("assignments");
    assert_eq!(partial.as_array().unwrap().len(), 5);
    home.done(&request("mika", "file", "bus", "page", reading()));
    home.done(&publish());
    home.reopen();
    home.hold = false;
    let reply = home.done(&send);
    let jobs = home.rows("assignments");
    let pairs: Vec<_> = jobs
        .as_array()
        .unwrap()
        .iter()
        .map(|j| (&j["kind"], &j["assistant"]))
        .collect();
    assert_eq!(
        json!(pairs),
        json!([
            ["finds", "mika"],
            ["finds", "sora"],
            ["pages", "mika"],
            ["pages", "sora"],
            ["companies", "mika"],
            ["companies", "sora"]
        ])
    );
    let binding = |i: usize| home.lookup(&jobs[i]["event_id"])["binding"].clone();
    assert_eq!(binding(0)["outside_index"], true);
    assert_eq!(binding(1)["summary"], true);
    assert_eq!(binding(0)["items"], json!(["a"]));
    assert_eq!(binding(1)["items"], json!(["b"]));
    assert_eq!(binding(2)["items"], json!(["a", "d"]));
    assert_eq!(binding(3)["items"], json!(["b"]));
    assert_eq!(binding(4)["items"], json!(["ace", "cab"]));
    assert_eq!(binding(5)["items"], json!(["bee"]));
    assert_eq!(binding(3)["snapshot"], home.inputs["snapshot"]);
    assert_eq!(jobs[2], partial[2]);
    assert_eq!(jobs[4], partial[3]);
    assert_eq!(home.done(&send), reply);
    assert_eq!(home.tasks("mika").len(), 3);
    assert_eq!(home.tasks("sora").len(), 3);
}

#[test]
fn preview_and_reentry_reconcile_acceptance_and_a_held_cancellation() {
    let mut home = Home::start();
    let mut send = dispatch();
    send["context"]["rights"]["assistants"] = json!(["sora", "mika"]);
    send["context"]["limits"]["pages"] = json!(1);
    let mut dry = send.clone();
    dry["args"]["mode"] = json!("preview");
    let preview = home.preview(&dry);
    let page = &preview["data"]["dispatches"][2];
    assert_eq!(page["binding"]["assistant"], "sora");
    assert_eq!(page["binding"]["items"], json!(["a"]));
    // The bus accepted the page but the journal was not committed.
    home.accept("lead-a", &page["event_id"], &page["binding"]);
    home.reopen();
    let retry = home.preview(&dry);
    assert_eq!(retry["data"]["dispatches"].as_array().unwrap().len(), 5);
    assert_eq!(retry["data"]["rows"], preview["data"]["rows"]);
    // A recorded event without acceptance still needs delivery. The one
    // accepted task must not be duplicated, even under a new call id.
    home.inputs["assignments"] = home.store("assignments", &json!({"rows": retry["data"]["rows"]}));
    send["context"]["event_id"] = json!("repair");
    home.done(&send);
    assert_eq!(home.rows("assignments"), preview["data"]["rows"]);
    assert_eq!(home.tasks("mika").len(), 3);
    assert_eq!(home.tasks("sora").len(), 3);

    send["args"]["day"] = json!("2026-12-18");
    home.hold = true;
    home.partial_deal(&send);
    assert_eq!(home.lookup(&page["event_id"])["state"], "waiting");
    let partial = home.read("assignments")["data"].take();
    assert_eq!(
        partial["pending_cancellations"][0]["event_id"],
        page["event_id"]
    );
    let accepted = partial["rows"].as_array().unwrap();
    assert_eq!(accepted.len(), 5);
    assert!(accepted.iter().all(|r| r["day"] == send["args"]["day"]));
    home.reopen();
    home.hold = false;
    home.done(&send);
    assert_eq!(home.lookup(&page["event_id"])["state"], "cancelled");
    let repaired = home.rows("assignments");
    assert_eq!(repaired[2]["day"], send["args"]["day"]);
    assert_eq!(
        home.lookup(&repaired[2]["event_id"])["binding"]["items"],
        json!(["a"])
    );
    assert_eq!(home.tasks("sora").len(), 6);
}

#[test]
fn repair_unaccepted_slots_against_current_pins_not_obsolete_event_ids() {
    let mut home = Home::start();
    let mut dry = dispatch();
    dry["args"]["mode"] = json!("preview");
    let plan = home.preview(&dry)["data"].take();
    let accepted = &plan["dispatches"][2];
    home.accept("lead-a", &accepted["event_id"], &accepted["binding"]);
    home.inputs["assignments"] = home.store("assignments", &json!({"rows": plan["rows"]}));
    let mut next = snapshot();
    next["companies"].as_array_mut().unwrap().insert(
        0,
        json!({"company_id": "bee", "rank": 5, "href": "https://other.test"}),
    );
    home.inputs["snapshot"] = home.store("snapshot", &next);
    home.reopen();

    let repair = home.preview(&dry)["data"].take();
    assert_eq!(repair["dispatches"].as_array().unwrap().len(), 5);
    assert_eq!(repair["rows"][2], plan["rows"][2]);
    for job in repair["dispatches"].as_array().unwrap() {
        assert_eq!(job["binding"]["snapshot"], home.inputs["snapshot"]);
    }
    home.done(&dispatch());
    let tasks = home.rows("assignments");
    assert_eq!(tasks, repair["rows"]);
    assert_eq!(home.tasks("mika").len(), 3);
    assert_eq!(home.tasks("sora").len(), 3);
    let company = home.lookup(&tasks[5]["event_id"]);
    assert_eq!(company["binding"]["items"], json!(["bee"]));
    let mut review = request(
        "sora",
        "file",
        "status",
        "review",
        opinion("sora", "bee", "https://other.test", "yes"),
    );
    home.refused(&review);
    review["args"]["body"]["evidence_ref"] = json!("https://bee.test");
    home.done(&review);
}

#[test]
fn filtered_pages_need_a_page_but_no_prior_filing() {
    let mut home = Home::start();
    let mut view = snapshot();
    view["rows"][0]["missing"] = json!([]);
    view["rows"][0]["raw"] = json!("PRIVATE");
    view["rows"][1]["not_found"] = json!(["remote"]);
    view["rows"][2]["open"] = json!(false);
    view["rows"][5]["company_id"] = json!("hidden");
    view["companies"].as_array_mut().unwrap().push(json!({
        "company_id": "hidden", "rank": 0, "href": "https://hidden.test"
    }));
    home.inputs["snapshot"] = home.store("snapshot", &view);
    let read = request("mika", "snapshot-read", "bus", "view", json!({}));
    let scoped = home.done(&read);
    assert!(scoped["data"]["rows"][1].get("raw").is_none());
    let mut dry = request("mika", "assign", "addressed", "plan", json!({}));
    dry["args"]["mode"] = json!("preview");
    let jobs = home.preview(&dry)["data"]["dispatches"].take();
    assert_eq!(jobs.as_array().unwrap().len(), 5);
    assert_eq!(jobs[2]["binding"]["kind"], "pages");
    assert_eq!(jobs[2]["binding"]["items"], json!(["b"]));
    assert_eq!(jobs[3]["binding"]["items"], json!(["ace", "cab"]));
    assert_eq!(jobs[4]["binding"]["items"], json!(["bee"]));
}

#[test]
fn a_foreign_waiting_task_does_not_block_my_other_queues() {
    let mut home = Home::start();
    let mut dry = dispatch();
    dry["args"]["mode"] = json!("preview");
    let mut plan = home.preview(&dry)["data"].take();
    home.grant("ren", "mika");
    for (index, job) in plan["dispatches"].as_array().unwrap().iter().enumerate() {
        let sender = if index == 2 { "ren" } else { "lead-a" };
        home.accept(sender, &job["event_id"], &job["binding"]);
    }
    home.revoke("ren", "mika");
    plan["rows"][2]["sender"] = json!("ren");
    let foreign = &plan["rows"][2]["event_id"];
    home.inputs["assignments"] = home.store("assignments", &json!({"rows": plan["rows"]}));
    home.reopen();

    let mut next = dispatch();
    next["args"]["day"] = json!("2026-12-18");
    home.done(&next);
    let renewed = home.read("assignments")["data"].take();
    assert_eq!(renewed["handover"], json!([foreign]));
    assert_eq!(home.lookup(foreign)["state"], "waiting");
    for i in [0, 1, 3, 4, 5] {
        let prior = &plan["rows"][i]["event_id"];
        assert_eq!(home.lookup(prior)["state"], "cancelled");
    }
    assert_eq!(renewed["rows"].as_array().unwrap().len(), 6);
    for job in renewed["rows"].as_array().unwrap() {
        assert_eq!(home.lookup(&job["event_id"])["sender"], "lead-a");
    }
}

#[test]
fn page_and_company_readings_retire_only_their_own_work() {
    let mut home = Home::start();
    let mut view = snapshot();
    view["rows"][0]["readings"] = json!([{"kind": "company", "key": "bee"}]);
    view["rows"][0]["missing"] = json!(["hours"]);
    home.inputs["snapshot"] = home.store("snapshot", &view);
    let mut dry = dispatch();
    dry["args"]["mode"] = json!("preview");
    let plan = home.preview(&dry)["data"]["dispatches"].take();
    assert_eq!(plan[3]["binding"]["items"], json!(["b"]));
    assert_eq!(plan[4]["binding"]["items"], json!(["ace"]));
    assert_eq!(plan[5]["binding"]["items"], json!(["cab"]));

    let mut missing = request("sora", "file", "bus", "absent", reading());
    missing["args"]["body"] = json!({
        "kind": "field", "key": "b", "field": "hours", "value": true,
        "evidence_ref": "https://b.test"
    });
    home.refused(&missing);
    missing["args"]["body"]["value"] = json!("not_found");
    missing["args"]["body"]["evidence_ref"] = Value::Null;
    home.done(&missing);
    home.done(&publish());
    let log = home.rows("readings");
    assert_eq!(log[0]["field"], "hours");
    assert_eq!(log[0]["value"], "not_found");
    let updated = home.preview(&dry)["data"]["dispatches"].take();
    assert_eq!(updated[2]["binding"]["items"], json!(["a"]));
    assert_eq!(updated[3]["binding"]["items"], json!(["d"]));
}

#[test]
fn renew_only_my_waiting_queues_and_cancel_emptied_queues() {
    let mut home = Home::start();
    home.grant("ren", "mika");
    let legacy = json!({"assistant": "mika", "day": "2026-12-16", "kind": "finds"});
    home.accept("ren", &json!("old"), &legacy);
    home.revoke("ren", "mika");
    home.inputs["assignments"] = home.store(
        "assignments",
        &json!({"rows": [{
            "assistant": "mika",
            "day": "2026-12-16",
            "kind": "finds",
            "event_id": "old",
            "sender": "ren"
        }]}),
    );
    let mut send = dispatch();
    home.refused(&send);
    let mut preview = send.clone();
    preview["args"]["mode"] = json!("preview");
    let summary = home.preview(&preview);
    assert_eq!(summary["data"]["handover"], json!(["old"]));
    assert_eq!(summary["data"]["cancellations"], json!([]));
    send["args"]["body"]["handover"] = json!(["wrong"]);
    home.refused(&send);
    send["args"]["body"]["handover"] = json!(["old"]);
    let accepted = home.done(&send);
    assert_eq!(home.read("assignments")["data"]["handover"], json!(["old"]));
    assert_eq!(home.done(&dispatch()), accepted);
    let jobs = home.rows("assignments");
    let taken = home.lookup(&jobs[2]["event_id"]);
    home.seat(
        "mika",
        "mika",
        "tasks.accept",
        json!({"task": taken["ref"]}),
    );
    home.seat(
        "mika",
        "mika",
        "tasks.finish",
        json!({"task": taken["ref"], "result": "read"}),
    );
    home.done(&request(
        "sora",
        "file",
        "status",
        "opinion-ace",
        opinion("sora", "ace", "https://ace.test", "yes"),
    ));
    home.done(&publish());
    home.reopen();
    send["args"]["day"] = json!("2026-12-18");
    send["context"]["limits"]["pages"] = json!(1);
    send["context"]["limits"]["companies"] = json!(1);
    home.done(&send);
    assert_eq!(home.lookup(&json!("old"))["state"], "waiting");
    assert_eq!(home.lookup(&jobs[2]["event_id"])["state"], "completed");
    for i in [0, 1, 3, 4, 5] {
        assert_eq!(home.lookup(&jobs[i]["event_id"])["state"], "cancelled");
    }
    let renewed = home.rows("assignments");
    let binding = |i: usize| home.lookup(&renewed[i]["event_id"])["binding"].clone();
    assert_eq!(binding(2)["items"], json!(["a"]));
    assert_eq!(binding(4)["items"], json!(["bee"]));
    assert_eq!(binding(5)["items"], json!(["cab"]));

    // Exhaust the companies queue, preview day 3, then renew: stale waiting companies
    // predecessors are cancelled and zero empty companies handoffs are sent.
    home.done(&request(
        "sora",
        "file",
        "status",
        "opinion-bee",
        opinion("sora", "bee", "https://bee.test", "yes"),
    ));
    home.done(&request(
        "mika",
        "file",
        "bus",
        "opinion-cab",
        opinion("mika", "cab", "https://cab.test", "yes"),
    ));
    home.done(&publish());
    home.reopen();
    let mut day3 = send.clone();
    day3["args"]["day"] = json!("2026-12-19");
    let mut day3_preview = day3.clone();
    day3_preview["args"]["mode"] = json!("preview");
    let dry = home.preview(&day3_preview);
    assert_eq!(dry["data"]["rows"].as_array().unwrap().len(), 4);
    assert_eq!(dry["data"]["cancellations"].as_array().unwrap().len(), 6);
    home.done(&day3);
    assert_eq!(home.lookup(&renewed[4]["event_id"])["state"], "cancelled");
    assert_eq!(home.lookup(&renewed[5]["event_id"])["state"], "cancelled");
    assert_eq!(home.lookup(&json!("old"))["state"], "waiting");
    let final_rows = home.rows("assignments");
    let final_pairs: Vec<_> = final_rows
        .as_array()
        .unwrap()
        .iter()
        .map(|j| (&j["kind"], &j["assistant"]))
        .collect();
    assert_eq!(
        json!(final_pairs),
        json!([
            ["finds", "mika"],
            ["finds", "sora"],
            ["pages", "mika"],
            ["pages", "sora"]
        ])
    );
}

#[test]
fn one_filing_per_actor_event_and_shared_limits_across_routes() {
    let mut home = Home::start();
    let mut first = request("mika", "file", "bus", "one", find());
    first["context"]["limits"]["finds"] = json!(1);
    let mut invalid = first.clone();
    invalid["args"]["body"]["source"] = json!("file:///private");
    home.refused(&invalid);
    invalid["args"]["body"] = find();
    invalid["args"]["body"]["score"] = json!(true);
    home.refused(&invalid);
    invalid["args"]["body"] = find();
    invalid["args"]["body"]["fields"]["title"] = json!(false);
    home.refused(&invalid);
    let accepted = home.done(&first);
    assert_eq!(home.done(&first), accepted);
    let mut changed = first.clone();
    changed["args"]["body"]["score"] = json!(20);
    let conflict = home.apply(&changed, "conflict");
    assert_eq!(conflict["outputs"], json!({}));
    assert!(conflict["data"].is_null());
    assert_eq!(home.head("filings"), accepted["outputs"]["filings"]["rev"]);
    let mut second = request("mika", "file", "status", "two", find());
    second["context"]["limits"]["finds"] = json!(1);
    second["args"]["body"]["score"] = json!(20);
    home.refused(&second);
    assert_eq!(home.done(&mine("sora"))["data"]["rows"], json!([]));
    let mut other = request("sora", "file", "status", "one", find());
    other["context"]["limits"]["finds"] = json!(1);
    home.done(&other);
    home.reopen();
    home.refused(&second);
    second["context"]["limits"]["finds"] = json!(2);
    home.done(&second);
    let mine_mika = home.done(&mine("mika"))["data"]["rows"].take();
    let mine_sora = home.done(&mine("sora"))["data"]["rows"].take();
    assert_eq!(mine_mika.as_array().unwrap().len(), 2);
    assert_eq!(mine_sora.as_array().unwrap().len(), 1);
    assert_ne!(mine_sora[0]["id"], mine_mika[1]["id"]);
    assert_eq!(mine_mika[0]["actor"], "mika");
    assert_eq!(mine_mika[0]["at_ms"], 100);
    assert_eq!(mine_mika[0]["score"], 20);
    assert_eq!(mine_mika[0]["status"], "unverified");
    assert_eq!(mine_mika[0]["fields"], find()["fields"]);
    assert_eq!(mine_mika[0]["source"], find()["source"]);
    let both = home.done(&publish());
    assert_eq!(both["outputs"].as_object().unwrap().len(), 2);
    assert_eq!(
        home.rows("finds"),
        json!([mine_mika[1], mine_sora[0], mine_mika[0]])
    );
    assert_eq!(home.rows("readings"), json!([]));
    assert_eq!(home.done(&publish()), both);
    second["args"]["day"] = json!("2026-12-18");
    second["context"]["event_id"] = json!("three");
    home.done(&second);
    home.done(&publish());
    assert_eq!(home.rows("finds").as_array().unwrap().len(), 4);

    // A second copy of a sealed filing cannot consume another slot on replay.
    let mut rows = home.rows("filings");
    let duplicate = rows[0].clone();
    rows.as_array_mut().unwrap().push(duplicate);
    home.inputs["filings"] = home.store("filings", &json!({"rows": rows}));
    home.refused(&mine("mika"));
    home.refused(&publish());
    home.refused(&second);
}

#[test]
fn validate_evidence_and_publish_distinct_opinions_in_commit_order() {
    let mut home = Home::start();
    let field = request("mika", "file", "bus", "a", reading());
    for (k, v) in [
        ("key", json!("gone")),
        ("key", json!("PRIVATE")),
        ("field", json!("other")),
        ("value", json!(1)),
        ("value", json!("not_found")),
        ("actor", json!("sora")),
        ("principal", json!("sora")),
        ("scope", json!("all")),
        ("route", json!("status")),
        ("limits", json!({})),
        ("evidence_ref", json!("https://b.test")),
        ("evidence_ref", Value::Null),
    ] {
        let mut bad = field.clone();
        bad["args"]["body"][k] = v;
        home.refused(&bad);
    }
    let sora = request(
        "sora",
        "file",
        "status",
        "a",
        opinion("sora", "ace", "https://ace.test", "yes"),
    );
    for (k, v) in [
        ("author", "mika"),
        ("value", "maybe"),
        ("quote", " "),
        ("company_id", "bee"),
        ("evidence_ref", "x"),
    ] {
        let mut bad = sora.clone();
        bad["args"]["body"][k] = json!(v);
        home.refused(&bad);
    }
    assert!(home.head("filings").is_null());
    home.done(&field);
    home.done(&sora);
    home.done(&publish());
    let prefix = home.rows("readings");
    home.done(&request("mika", "file", "status", "find", find()));
    let mut mika = request(
        "mika",
        "file",
        "bus",
        "opinion",
        opinion("mika", "ace", "https://ace.test", "no"),
    );
    mika["context"]["now_ms"] = json!(50);
    home.done(&mika);
    let mut next = field.clone();
    next["context"]["event_id"] = json!("missing");
    next["args"]["body"] = json!({
        "kind": "field",
        "key": "b",
        "field": "remote",
        "value": "not_found",
        "evidence_ref": null
    });
    next["context"]["limits"]["field_filings"] = json!(1);
    home.refused(&next);
    next["context"]["limits"]["field_filings"] = json!(2);
    home.done(&next);
    mika["context"]["event_id"] = json!("extra");
    mika["context"]["limits"]["company_filings"] = json!(1);
    home.refused(&mika);
    home.reopen();
    // A stale second projection must stop publication before writing the first.
    let finds = home.inputs["finds"].take();
    home.inputs["finds"] = json!({"ref": document_ref("finds"), "rev": "stale"});
    let conflict = home.stage(&publish());
    assert_eq!(conflict["status"], "conflict");
    assert_eq!(conflict["outputs"], json!({}));
    assert!(conflict["data"].is_null());
    assert_eq!(home.head("readings"), home.inputs["readings"]["rev"]);
    home.inputs["finds"] = finds;
    home.done(&publish());
    let log = home.rows("readings");
    let opportunities = home.rows("finds");
    assert_eq!(opportunities.as_array().unwrap().len(), 1);
    assert_eq!(home.done(&mine("mika"))["data"]["rows"], opportunities);
    assert_eq!(home.done(&mine("sora"))["data"]["rows"], json!([]));
    assert_eq!(log.as_array().unwrap().len(), 4);
    assert_eq!(json!([log[0], log[1]]), prefix);
    assert_eq!(log[0]["field"], "remote");
    assert_eq!(log[0]["value"], true);
    assert_eq!(log[0]["evidence_ref"], "https://a.test");
    assert_eq!(log[1]["key"], "ace");
    assert_eq!(log[1]["actor"], "sora");
    assert_eq!(log[1]["value"], "yes");
    assert_eq!(log[2]["author"], "mika");
    assert_eq!(log[2]["quote"], "Remote first");
    assert_eq!(log[2]["value"], "no");
    assert_eq!(log[3]["value"], "not_found");
    assert!(log[3]["evidence_ref"].is_null());
}
