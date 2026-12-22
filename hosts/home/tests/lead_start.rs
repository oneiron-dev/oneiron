//! A real named start over a local door. The Owner only provisions the vault.
#[path = "../src/native/lead_start.rs"]
mod lead_start;
use core_gate::core_body::part_b::people;
use core_pack_api::base::{
    fingerprint::{Id, Purpose, file_hash},
    hex,
    register::Name,
};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::{Axis, Place};
use host_node::{
    door::{self, OwnKey},
    hook::stream::StartReceipt,
};
use lead_start::{Input, Opening, open};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
}

struct Person {
    id: String,
    key: PathBuf,
}

fn enrol(v: &mut Vault, place: Place, name: &str, powers: &[Name]) -> Person {
    let args = people::InviteArgs {
        kind: PersonKind::Human,
        label: name.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let who: people::Invited = v.owner(people::INVITE, &args, place);
    let accept = people::InvitationArgs {
        invitation: who.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(who.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    if !powers.is_empty() {
        v.give(Holder::person(who.person), None, powers, Reach::Vault);
    }
    let key = v.machine.folder().join(name);
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&key).unwrap().enrol_args(vault, who.person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    Person {
        id: who.person.0.to_hex(),
        key,
    }
}

struct Case {
    machine: Machine,
    door: PathBuf,
    place: Value,
    lead: Person,
    resident: Person,
    carrier: Person,
    peer: Person,
    provisioner: Person,
}

struct Stop<'a>(&'a Path, std::process::Child);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        if door::ask(self.0, "stop", &json!({})).is_err() {
            let _ = self.1.kill();
        }
        let _ = self.1.wait();
    }
}

fn vault(board: bool, test: impl FnOnce(&Case, &str, (&str, &str))) {
    let place = Place::whole_world(Id::of(Purpose::new("test.lead"), &[b"tide"]));
    let mut v = Vault::open(build());
    // Install on the same time scale as the command that will serve the vault.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    v.machine
        .at((now - Duration::from_secs(60)).as_millis() as u64);
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    if board {
        v.install(&pack_context_board::declaration());
    }
    v.never_ask_for_reversible_work();
    let lead = enrol(&mut v, place, "Pip", &[]);
    let resident = enrol(&mut v, place, "Quill", &[]);
    let carrier = enrol(&mut v, place, "Mica", &[pack_talk::powers::CARRY_ANSWER]);
    let peer = enrol(&mut v, place, "Finch", &[]);
    let provisioner = enrol(&mut v, place, "Briar", &[Name::new("setting.set")]);
    v.close();
    let c = Case {
        door: v.machine.keys().join("door"),
        machine: v.machine,
        place: json!(place),
        lead,
        resident,
        carrier,
        peer,
        provisioner,
    };
    let log = c.machine.folder().join("door.log");
    let server = Command::new(env!("CARGO_BIN_EXE_oneiron"))
        .env_clear()
        .arg("run")
        .arg(c.machine.data())
        .arg(c.machine.keys())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).unwrap())
        .spawn()
        .unwrap();
    let mut stop = Stop(&c.door, server);
    let at = Instant::now();
    while UnixStream::connect(&c.door).is_err() {
        assert!(
            stop.1.try_wait().unwrap().is_none() && at.elapsed() < Duration::from_secs(20),
            "{}",
            fs::read_to_string(&log).unwrap()
        );
        thread::yield_now();
    }
    let provision = |place: Place, verb: &str, args: Value| {
        let reply = door::ask(
            &c.door,
            "call",
            &json!({"verb":verb,"args":args,"place":place}),
        )
        .unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    };
    for kind in ["plan", "decision", "result", "memory"] {
        provision(
            place,
            "notes.kind.register",
            json!({"kind":kind,"name":kind,"level":"writer_only",
                "extraction":"allowed","retention":"durable","archive_after_days":null}),
        );
    }
    let room = |at: Place| {
        let id = provision(at, "scope.make_room", Value::Null);
        for p in [&c.lead, &c.resident, &c.carrier] {
            provision(
                at,
                "scope.add_to_room",
                json!({"room":id,"who":p.id,"history":"Full","role":null}),
            );
        }
        id.as_str().unwrap().to_owned()
    };
    let other = Place {
        relationship: Axis::One(Id::of(Purpose::new("test.lead"), &[b"inlet"])),
        ..place
    };
    test(&c, &room(place), (&room(other), &json!(other).to_string()));
}

impl Case {
    fn call(&self, p: &Person, verb: &str, args: Value) -> Value {
        self.call_at(&self.place.to_string(), p, verb, args)
    }
    fn call_at(&self, place: &str, p: &Person, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&p.key).unwrap();
        let place: Value = serde_json::from_str(place).unwrap();
        let params = json!({"verb":verb,"args":args,"place":place});
        let (reply, _) = door::call_as(&self.door, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        assert_eq!(reply["result"]["receipt"]["actor"]["id"], p.id);
        reply["result"]["output"].clone()
    }
    fn set(&self, key: &str, n: usize) {
        self.call(
            &self.provisioner,
            "setting.set",
            json!({"key":key,"place":"Vault","value":{"Int":n}}),
        );
        assert_eq!(
            self.call(&self.lead, "setting.read", json!(key))["value"]["Int"],
            n
        );
    }
    fn note(&self, kind: &str, title: &str, text: &str, tags: &[&str]) -> String {
        self.note_at(&self.place.to_string(), kind, title, text, tags)
    }
    fn note_at(&self, place: &str, kind: &str, title: &str, text: &str, tags: &[&str]) -> String {
        let params = json!({"kind":kind,"title":title,"text":text,"tags":tags,"about":[],
            "source":"UserStated","written_from":[],"origin":null,
            "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}});
        self.call_at(place, &self.lead, "notes.create", params)["note"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn edit(&self, id: &str, text: &str) {
        self.call(
            &self.lead,
            "memory.edit_document",
            json!({"entity":id,"replace":text,"at":null,"source":"UserStated","written_from":[]}),
        );
    }
    fn post(&self, room: &str, from: &Person, to: &Person, text: &str) -> Value {
        let page = self.call(
            from,
            "talk.read.room",
            json!({"room":room,"after":null,"rows":1}),
        );
        let params = json!({"placing":{"room":room,"head":page["head"],"addressed":[{"Person":to.id}]},
            "parts":[{"text":text}],"end":"Complete"});
        let out = self.call(from, "talk.turn.post", params);
        out["turn"].clone()
    }
    fn end(&self, i: &Input<'_>, o: &Opening) {
        let mut child = Command::new(i.program)
            .env_clear()
            .env(door::DOOR_VAR, &self.door)
            .arg("--as")
            .arg(i.key)
            .args(["hook", "end", "--room", i.room, "--place", i.place])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let msg = json!({"session_id":i.session,"asked":i.wake,"said":"finished"});
        writeln!(child.stdin.take().unwrap(), "{msg}").unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.starts_with(&format!("kept turn {}", o.turn)), "{text}");
    }
    fn step(&self, i: &Input<'_>) -> (Opening, StartReceipt, String) {
        let o = open(i).unwrap();
        let r: StartReceipt = serde_json::from_slice(
            &fs::read(
                i.key
                    .join("start-receipts")
                    .join(format!("{}.json", o.turn)),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(r.turn, o.turn);
        assert_eq!(r.bytes, o.fitted.len());
        assert!(r.bytes <= r.byte_limit);
        assert_eq!(r.blake3, hex::encode(&file_hash(o.fitted.as_bytes())));
        assert_eq!(r.model_calls, 0);
        let posted = self.call_at(
            i.place,
            &self.lead,
            "talk.read.turn",
            json!({"room":i.room,"turn":o.turn}),
        );
        let turn = &posted["turn"];
        assert_eq!(turn["end"], "Incomplete");
        assert_eq!(turn["row"]["author"], self.lead.id);
        let first = turn["messages"][0]["text"].as_str().unwrap();
        assert!(first.ends_with(&format!("asked: {}", i.wake)));
        for hit in &r.recall {
            assert!(
                first
                    .lines()
                    .next()
                    .unwrap()
                    .contains(&format!("{} {}", hit.kind, hit.id))
            );
            assert!(o.fitted.contains(&hit.id));
        }
        let (system, data) = o.input(i).unwrap();
        assert_eq!(system, i.system);
        if !o.fitted.is_empty() {
            assert_eq!(data.matches(&o.fitted).count(), 1);
        }
        assert!(data.contains(i.wake));
        (o, r, data)
    }
}

fn input<'a>(c: &'a Case, room: &'a str, place: &'a str) -> Input<'a> {
    Input {
        program: Path::new(env!("CARGO_BIN_EXE_oneiron")),
        door: &c.door,
        key: &c.lead.key,
        person: &c.lead.id,
        place,
        room,
        session: "sail",
        model: "paper",
        system: "Use the evidence.",
        wake: "lighthouse",
        steps: "",
        prior: None,
        compact: false,
        window: usize::MAX,
        reserve: 7,
        measure: |s, d| s.len() + d.len(),
    }
}

// Forward the real signed calls, withholding one list and the ranking read.
// The reader must not turn either refusal into negative evidence.
fn refused(c: &Case, i: &Input<'_>) -> (Opening, StartReceipt, String) {
    let path = c.machine.folder().join("filtered");
    let socket = UnixListener::bind(&path).unwrap();
    struct Finish<'a>(&'a Path);
    impl Drop for Finish<'_> {
        fn drop(&mut self) {
            let _ = UnixStream::connect(self.0);
        }
    }
    thread::scope(|s| {
        let listener = s.spawn(|| {
            let mut ranks = 0;
            let mut lists = 0;
            for conn in socket.incoming() {
                let mut conn = conn.unwrap();
                let mut line = String::new();
                if BufReader::new(&conn).read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let req: Value = serde_json::from_str(&line).unwrap();
                let mut real = UnixStream::connect(&c.door).unwrap();
                real.write_all(line.as_bytes()).unwrap();
                line.clear();
                BufReader::new(real).read_line(&mut line).unwrap();
                let mut reply: Value = serde_json::from_str(&line).unwrap();
                let mut filter = |call: &Value, out: &mut Value| {
                    if call["verb"] == "notes.find" {
                        ranks += 1;
                    } else if call["verb"] == "notes.list" && call["args"]["kind"] == "result" {
                        lists += 1;
                    } else {
                        return;
                    }
                    *out = json!({"error":{"code":"gate.not_available_here",
                            "message":"refused (gate.not_available_here): read unavailable"}});
                };
                if req["method"] == "call" {
                    filter(&req["params"], &mut reply);
                }
                if req["method"] == "calls"
                    && let Some(calls) = req["params"]["calls"].as_array()
                {
                    for (pos, call) in calls.iter().enumerate() {
                        filter(call, &mut reply["result"]["answers"][pos]);
                    }
                }
                let _ = writeln!(conn, "{reply}");
            }
            (ranks, lists)
        });
        let finish = Finish(&path);
        let result = c.step(&Input { door: &path, ..*i });
        drop(finish);
        let (ranks, lists) = listener.join().unwrap();
        assert_eq!(ranks, 1);
        assert!(lists > 0);
        result
    })
}

fn cursor(i: &Input<'_>, r: &StartReceipt) -> PathBuf {
    i.key
        .join("start-cursors")
        .join(hex::encode(&file_hash(r.scope.to_string().as_bytes())))
}

#[test]
fn lead_start() {
    vault(true, |c, room, (other, there)| {
        let place = c.place.to_string();
        let i = input(c, room, &place);
        assert!(
            open(&Input {
                person: &c.peer.id,
                key: &c.peer.key,
                ..i
            })
            .is_err()
        );
        c.set("board.start.rank_ms", 5000);
        // A start shows the notes inside its place, and `there` is inside `place`: both rooms' starts show this one.
        let charter = c.note_at(
            there,
            "plan",
            "Rules",
            "Watch the tide.\nCheck the mast.",
            &["charter"],
        );
        let handover = c.note("plan", "carried ledger", "Find the blueprints.", &[]);
        let plan = c.note("plan", "Today", "Check the moorings.", &[]);
        // "Today" is newer than the handover: ONE line names that, with the call that reads it whole.
        let read = format!(
            "memory.read_document_at {{\"document\":{{\"entity\":\"{handover}\",\"fork\":null}},\"at\":null}}"
        );
        let named = |data: &str| {
            let head = format!("- note {handover}: \"carried ledger\" (");
            data.lines()
                .any(|l| l.starts_with(&head) && l.ends_with(&read))
                && !data.contains("Find the blueprints.")
        };
        let decision = c.note("decision", "Mend the sail", "Canvas chosen.", &[]);
        let result = c.note("result", "Deck dry", "Deck inspected.", &[]);
        let old = c.note("memory", "Fresnel lens", "lighthouse", &[]);
        for n in 0..20 {
            c.note("memory", &format!("supply {n}"), "extra cord", &[]);
        }
        let question = c.post(room, &c.resident, &c.lead, "Where is the compass?");
        let question_key = pack_talk::kept_forms::turn_row_key(
            serde_json::from_value(json!(room)).unwrap(),
            serde_json::from_value(question.clone()).unwrap(),
        );
        c.call(
            &c.lead,
            "board.pin.put",
            json!({"row":question_key,"reason":"pin the bearings"}),
        );
        let ask = c.post(room, &c.lead, &c.resident, "Report on the anchor.");
        let text = format!(
            "Inspection notes: {}\nTicket returned: anchor secured.",
            "no corrosion; ".repeat(10)
        );
        let answer = c.call(
            &c.carrier,
            "talk.turn.carry_answer",
            json!({"room":room,"ask":ask,"text":text}),
        );
        let (a, first, data) = c.step(&i);
        assert_eq!(first.frame, "keyframe");
        assert!(first.recall.iter().any(|h| h.id == old));
        for word in [
            "Watch the tide.",
            "Check the mast.",
            read.as_str(),
            "Check the moorings.",
            "Mend the sail",
            "Deck dry",
            "Fresnel lens",
            "Where is the compass?",
            "Ticket returned: anchor secured.",
            "pin the bearings",
        ] {
            assert_eq!(data.matches(word).count(), 1, "{word}: {data}");
        }
        assert!(named(&data), "{data}");
        for (kind, id) in [
            ("charter", &charter),
            ("plan", &plan),
            ("handover", &handover),
            ("decision", &decision),
            ("result", &result),
            ("answer", &answer["turn"].as_str().unwrap().to_owned()),
        ] {
            assert!(first.state.contains(&format!("{kind}:{id}")));
        }
        let ask_key = pack_talk::kept_forms::turn_row_key(
            serde_json::from_value(json!(room)).unwrap(),
            serde_json::from_value(ask).unwrap(),
        );
        c.call(
            &c.lead,
            "board.pin.put",
            json!({"row":ask_key,"reason":"pin the chain"}),
        );
        let step = Input {
            steps: "Step: measure the rope.",
            ..i
        };
        let (s, d) = a.input(&step).unwrap();
        assert_eq!(d.matches(step.steps).count(), 1);
        assert_eq!(d.matches("pin the chain").count(), 1);
        assert!(!data.contains("pin the chain"));
        assert!(d.find(step.steps).unwrap() < d.find("pin the bearings").unwrap());
        assert!(
            a.input(&Input {
                model: "other",
                ..step
            })
            .is_err()
        );
        let exact = s.len() + d.len() + i.reserve;
        assert!(
            a.input(&Input {
                window: exact - 1,
                ..step
            })
            .is_err()
        );
        assert_eq!(
            a.input(&Input {
                window: exact,
                ..step
            })
            .unwrap(),
            (s, d)
        );
        c.end(&i, &a);
        assert!(a.input(&i).is_err());
        let warm = Input {
            prior: Some(&a),
            ..i
        };
        let (b, same, data) = c.step(&warm);
        assert_eq!(same.frame, "delta");
        assert!(b.input(&i).is_err(), "a delta without its context");
        assert_eq!(same.base, Some(first.sequence));
        assert_eq!(same.epoch, first.epoch);
        assert!(data.contains("memory.read_document_at"));
        for word in [
            "Watch the tide.",
            "Find the blueprints.",
            "Check the moorings.",
            "Mend the sail",
            "Deck dry",
            "Ticket returned: anchor secured.",
            step.steps,
        ] {
            assert!(!data.contains(word), "{data}");
        }
        c.end(&warm, &b);
        c.edit(&plan, "Replace the moorings.");
        let next = c.note("decision", "Use hemp", "Rope selected.", &[]);
        let change = Input {
            prior: Some(&b),
            ..i
        };
        let (d, delta, data) = refused(c, &change);
        assert_eq!(delta.base, Some(same.sequence));
        assert!(delta.rank.starts_with("failed") && delta.recall.is_empty());
        assert!(!data.contains("Fresnel lens") && !data.contains(&old));
        assert!(data.contains("Replace the moorings.") && data.contains(&next));
        assert!(
            data.contains(&format!("- removed decision {decision}")),
            "{data}"
        );
        assert!(!data.contains(&format!("removed result {result}")));
        assert!(!data.contains("Watch the tide.") && !data.contains("Find the blueprints."));
        let cursor_data: Value =
            serde_json::from_slice(&fs::read(cursor(&i, &delta)).unwrap()).unwrap();
        assert!(cursor_data["delivered"][format!("result:{result}")].is_string());
        assert!(
            !cursor_data["delivered"]
                .as_object()
                .unwrap()
                .keys()
                .any(|s| s.starts_with("board:"))
        );
        c.end(&change, &d);
        c.edit(&charter, "Save the charts.");
        let changed = Input {
            prior: Some(&d),
            ..i
        };
        let (e, revised, data) = c.step(&changed);
        assert_eq!(revised.frame, "delta");
        assert!(data.contains("Save the charts.") && !data.contains("Watch the tide."));
        c.end(&changed, &e);
        let compact = Input {
            prior: Some(&e),
            compact: true,
            ..i
        };
        let (f, reset, data) = c.step(&compact);
        assert_eq!(reset.frame, "keyframe");
        assert_ne!(reset.epoch, revised.epoch);
        assert!(data.contains("Save the charts.") && data.contains("Replace the moorings."));
        c.end(&compact, &f);
        let (g, cold, data) = c.step(&i);
        assert_eq!(cold.frame, "keyframe");
        assert_ne!(cold.epoch, reset.epoch);
        assert!(data.contains("Save the charts.") && named(&data), "{data}");
        c.end(&i, &g);
        fs::remove_file(cursor(&i, &cold)).unwrap();
        let lost = Input {
            prior: Some(&g),
            ..i
        };
        let (h, again, data) = c.step(&lost);
        assert_eq!(again.frame, "keyframe");
        assert_ne!(again.epoch, cold.epoch);
        assert!(data.contains("Save the charts.") && data.contains("Replace the moorings."));
        c.end(&lost, &h);
        // A place holds one room, and a turn is posted at the place of its room.
        let switched = Input {
            place: there,
            room: other,
            prior: Some(&h),
            ..i
        };
        let (j, moved, data) = c.step(&switched);
        assert_eq!(moved.frame, "keyframe");
        assert_ne!(moved.epoch, again.epoch);
        assert!(data.contains("Save the charts.") && !data.contains("Where is the compass?"));
        c.end(&switched, &j);
    });
    vault(true, |c, room, _| {
        let place = c.place.to_string();
        let i = input(c, room, &place);
        let text = "水".repeat(240);
        let plan = c.note("plan", "Soundings", &text, &[]);
        let (wide, _, _) = c.step(&i);
        let limit = wide.fitted.find(&text).unwrap() + text.len() - 1;
        assert!(!wide.fitted.is_char_boundary(limit));
        c.end(&i, &wide);
        c.set("board.start.bytes", limit);
        let (small, cut, data) = c.step(&i);
        assert!(
            cut.cuts["bytes"].as_u64().unwrap() > 0
                && cut.recovery.contains(&format!("plan:{plan}"))
        );
        assert!(cut.state.is_empty() && !data.contains('水'));
        let args: Value = serde_json::from_str(
            data.lines()
                .find_map(|l| l.strip_prefix("memory.read_document_at "))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(args["document"]["entity"], plan);
        assert!(!args["at"].is_null());
        assert_eq!(
            c.call(&c.lead, "memory.read_document_at", args)["text"],
            text
        );
        c.end(&i, &small);
        c.set("board.start.bytes", 1);
        let tiny = Input {
            prior: Some(&small),
            ..i
        };
        let (empty, nothing, data) = c.step(&tiny);
        assert!(empty.fitted.is_empty() && nothing.state.is_empty() && !data.contains('水'));
        let saved: Value =
            serde_json::from_slice(&fs::read(cursor(&i, &nothing)).unwrap()).unwrap();
        assert_eq!(saved["delivered"], json!({}));
        c.end(&tiny, &empty);
        c.set("board.start.bytes", wide.fitted.len());
        let raised = Input {
            prior: Some(&empty),
            ..i
        };
        let (whole, retry, data) = c.step(&raised);
        assert!(retry.state.contains(&format!("plan:{plan}")));
        assert_eq!(data.matches(&text).count(), 1);
        c.edit(&plan, "Changed beneath a live step.");
        assert!(whole.input(&raised).is_err());
        c.end(&raised, &whole);
    });
    vault(false, |c, room, _| {
        let place = c.place.to_string();
        let i = input(c, room, &place);
        let plan = c.note("plan", "Cargo", "Stow the rope.", &[]);
        let old = c.note("memory", "Lamp oil", "lighthouse", &[]);
        let bare = open(&i).unwrap();
        assert!(bare.fitted.contains(&plan) && bare.fitted.contains(&old));
        assert_eq!(bare.input(&i).unwrap().1.matches(&bare.fitted).count(), 1);
        assert!(!i.key.join("start-receipts").exists());
        c.end(&i, &bare);
    });
}
