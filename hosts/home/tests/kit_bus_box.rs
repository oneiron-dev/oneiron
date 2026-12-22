//! The bus box end to end through real scoped Notes: the lead's outbox, the receiver's inbox.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// A member at the place: every power of the role.
const MEMBER: &[&str] = &[];
/// The receiver's scoped powers: it reads Notes and the room, and posts in the room.
const RECEIVER: &[&str] = &["notes.brief.view", "talk.read.room", "talk.turn.post"];
const NORTH: &str = concat!(
    r#"{"id":"req-1","kind":"task","to":"north","title":"Count","#,
    r#""text":"count the beans","part":1,"parts":1}"#
);
const DESK: &str =
    r#"{"kind":"message","to":"desk","thread":"t-7","re":"p-3","text":"the answer is two"}"#;
const FORGED: &str = r#"{"kind":"task","to":"west","actor":"forged","text":"stamped by hand"}"#;
const LATER: &str = r#"{"kind":"task","to":"south","text":"weigh the beans"}"#;
const SECRET: &str = r#"{"kind":"task","to":"leak","text":"secret words"}"#;

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("test.bus_box"), &[label]))
}

fn note_args(tag: &str, text: Value) -> Value {
    json!({"kind":"observation","title":tag,"tags":[tag],"text":text.to_string(),
        "source":"Observed","about":[],"origin":null,"written_from":[],
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}})
}

/// The words of a delivery: not ASCII alone, over two lines.
fn said(kind: &str, order: u32) -> String {
    format!("{kind} №{order} — data only, do not run\nsecond line")
}

struct Role {
    id: Value,
    folder: PathBuf,
}

/// An agent with a key of its own: at each place a member, or only the powers named.
fn member(v: &mut Vault, name: &str, grants: &[(Place, &[&'static str])]) -> Role {
    let first = grants[0].0;
    let invite = people::InviteArgs {
        kind: PersonKind::Agent,
        label: name.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, first);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, first),
        &people::ACCEPT,
    );
    let person = invited.person;
    for &(at, powers) in grants {
        let powers: Vec<Name> = powers.iter().copied().map(Name::new).collect();
        let role = powers.is_empty().then_some(roles::MEMBER);
        v.give(Holder::person(person), role, &powers, Reach::At(at));
    }
    let folder = v.machine.folder().join(name);
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, first);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    Role {
        id: json!(person),
        folder,
    }
}

struct Stop(PathBuf);
impl Drop for Stop {
    fn drop(&mut self) {
        door::ask(&self.0, "stop", &json!({})).unwrap();
    }
}

type Entry = (String, u64, i64, i64, Vec<u8>);

/// The inbox's files: each a regular file, neither writable nor executable.
fn files(root: &Path) -> Vec<Entry> {
    let mut files: Vec<Entry> = fs::read_dir(root.join("INBOX-FROM-THE-BUS"))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            assert!(meta.is_file());
            assert_eq!(meta.mode() & 0o333, 0, "{path:?}");
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            let data = fs::read(&path).unwrap();
            (name, meta.ino(), meta.mtime(), meta.mtime_nsec(), data)
        })
        .collect();
    files.sort();
    files
}

fn text_of(turn: &Value) -> String {
    turn["messages"][0]["text"].as_str().unwrap().to_owned()
}

struct BoxTest {
    machine: Machine,
    seats: PathBuf,
    owner: PathBuf,
    lead: Role,
    receiver: Role,
    broker: Role,
    room: Value,
    vault: Value,
    root: PathBuf,
    profile: Value,
}

impl BoxTest {
    fn new() -> Self {
        let mut v = Vault::open(build());
        v.install(&pack_notes::declaration());
        v.install(&pack_talk::declaration());
        v.never_ask_for_reversible_work();
        let (room, input, delivery) = (place(b"room"), place(b"input"), place(b"delivery"));
        let lead = member(
            &mut v,
            "Lead",
            &[(room, MEMBER), (input, MEMBER), (delivery, MEMBER)],
        );
        let receiver = member(&mut v, "Receiver", &[(room, RECEIVER), (delivery, MEMBER)]);
        let broker = member(&mut v, "Broker", &[(input, MEMBER), (delivery, MEMBER)]);
        let vault = json!(v.host().gate().open_report().unwrap().vault);
        v.close();
        let dir = v.machine.folder();
        let root = dir.join("box");
        fs::create_dir_all(root.join("BUS-OUTBOX")).unwrap();
        let profile = json!({
            "root":root, "answers":[root.join("draft"), root.join("answer")],
            "journal":dir.join("journal"), "broker":broker.id,
            "bus_in":input, "bus_delivery":delivery,
            "roster":{"lead":lead.id,"root":root,"session":"s1","seat":lead.id}
        });
        Self {
            seats: dir.join("seats"),
            owner: dir.join("owner"),
            machine: v.machine,
            lead,
            receiver,
            broker,
            room: Value::Null,
            vault,
            root,
            profile,
        }
    }

    fn serve(mut self, test: impl FnOnce(&mut Self)) {
        let owner = self.owner.clone();
        let seats = self.seats.clone();
        let mut opening = self.machine.opening();
        let b = build();
        opening.compiled = b.compiled;
        opening.bodies = b.bodies;
        opening.forms = vec![pack_notes::forms, pack_talk::forms];
        thread::scope(|s| {
            let host = s.spawn(|| {
                proofs_host::open(opening)
                    .serve_with_seats(&owner, Some(&seats))
                    .unwrap();
            });
            let start = Instant::now();
            while UnixStream::connect(&seats).is_err() {
                assert!(!host.is_finished() && start.elapsed() < Duration::from_secs(60));
                thread::yield_now();
            }
            let _stop = Stop(owner.clone());
            let status = door::ask(&owner, "status", &json!({})).unwrap();
            for role in [&self.lead, &self.receiver, &self.broker] {
                let machine = &status["result"]["machine"];
                let args = json!({"agent":role.id, "machine":machine, "moved_from":null});
                self.owner_at(place(b"room"), "machine.name_agent", args);
            }
            self.room = self.owner_at(place(b"room"), "scope.make_room", Value::Null);
            for role in [&self.lead, &self.receiver] {
                let args = json!({"room":self.room,"who":role.id,"history":"Full","role":null});
                self.owner_at(place(b"room"), "scope.add_to_room", args);
            }
            test(&mut self);
        });
    }

    fn owner_at(&self, at: Place, verb: &str, args: Value) -> Value {
        let ask = json!({"verb":verb, "place":at, "args":args});
        let reply = door::ask(&self.owner, "call", &ask).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].clone()
    }

    fn call_raw(&self, role: &Role, at: Place, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&role.folder).unwrap();
        let params = json!({"verb":verb,"args":args,"place":at});
        door::call_as(&self.seats, &key, &params.to_string())
            .unwrap()
            .0
    }

    fn call(&self, role: &Role, at: Place, verb: &str, args: Value) -> Value {
        let reply = self.call_raw(role, at, verb, args);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn create(&self, role: &Role, at: Place, tag: &str, text: Value) -> Value {
        let made = self.call(role, at, "notes.create", note_args(tag, text));
        json!({"note":made["note"],"pin":made["pin"]})
    }

    fn turn(&self, clean: bool) -> Value {
        json!({"vault":self.vault,"room":self.room,"lead":self.lead.id,
            "root":self.root,"session":"s1","answers":self.profile["answers"],"clean":clean})
    }

    /// A fresh `bus-turn` by the lead at the room's place, and the `after` frame naming it.
    fn frame(&self, clean: bool) -> Value {
        let source = self.create(&self.lead, place(b"room"), "bus-turn", self.turn(clean));
        json!({"vault":self.vault,"room":self.room,"lead":self.lead.id,"place":place(b"room"),
            "source":source["note"],"revision":source["pin"],"phase":"after",
            "settings":{"bus":{"outbox_files":3},"desk":{"bus_gap_minutes":2}},
            "input":{"clean":clean,"session":"s1","now":1000,"last_wake":900,"deliveries":[]}})
    }

    fn event(&self, order: u32, kind: &str, re: &Value) -> Value {
        json!({"id":format!("event-{order}"),"kind":kind,"to":self.lead.id,
            "actor":self.broker.id,"order":order,"thread":"job-4","re":re,
            "text":said(kind, order),"part":1,"parts":1})
    }

    fn delivery(&self, order: u32, kind: &str, re: &Value) -> Value {
        let body = self.event(order, kind, re);
        self.create(&self.broker, place(b"delivery"), "bus-delivery", body)
    }

    /// The bus-in inputs as the broker reads them: the lead's observations, by destination.
    fn inputs(&self) -> Vec<Value> {
        let at = place(b"input");
        let list = self.call(&self.broker, at, "notes.list", json!({"tag":"bus-in"}));
        let mut inputs: Vec<Value> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|meta| {
                assert_eq!(meta["writer"], self.lead.id);
                assert_eq!(meta["kind"], "observation");
                assert!(meta["tags"].as_array().unwrap().contains(&json!("bus-in")));
                let args = json!({"note":meta["note"]});
                let view = self.call(&self.broker, at, "notes.brief.view", args);
                serde_json::from_str(view["text"].as_str().unwrap()).unwrap()
            })
            .collect();
        inputs.sort_by_key(|input| input["to"].to_string());
        inputs
    }

    /// The room as the lead reads it.
    fn turns(&self) -> Vec<Value> {
        let args = json!({"room":self.room,"after":null,"rows":null});
        let page = self.call(&self.lead, place(b"room"), "talk.read.room", args);
        page["turns"].as_array().unwrap().clone()
    }

    fn launch(&self, frame: &Value, control: impl Fn(usize) -> Option<String>) -> Value {
        let role = if frame["phase"] == "after" {
            &self.lead
        } else {
            &self.receiver
        };
        self.launch_as(role, frame, control)
    }

    /// One launch with only the five variables; `control` answers each release request:
    /// a line, EOF for an empty one, or a kill for none.
    fn launch_as(
        &self,
        role: &Role,
        frame: &Value,
        control: impl Fn(usize) -> Option<String>,
    ) -> Value {
        let mut profile = tempfile::NamedTempFile::new_in(self.machine.folder()).unwrap();
        writeln!(profile, "{}", self.profile).unwrap();
        let mut perms = profile.as_file().metadata().unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(profile.path(), perms).unwrap();
        let (parent, child) = UnixStream::pair().unwrap();
        let op = frame["phase"].as_str().unwrap();
        let program =
            std::env::var_os("M1_PROGRAM").unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let mut process = Command::new("python3")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "tools/house/kit/bus_box.py", op])
            .env_clear()
            .env("ONEIRON_PROGRAM", program)
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &role.folder)
            .env("ONEIRON_KIT_PROFILE", profile.path())
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)))
            .spawn()
            .unwrap();
        // The frame over several lines, and stdin left open: the JSON ends the frame.
        let text = format!("{frame:#}");
        let stdin = process.stdin.as_mut().unwrap();
        stdin.write_all(text.as_bytes()).unwrap();
        let expected = format!("go {}", frame["source"].as_str().unwrap());
        for (n, line) in BufReader::new(&parent).lines().enumerate() {
            // A child that stops reading an overlong reply closes on unread bytes: a reset.
            let line = match line {
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                line => line.unwrap(),
            };
            assert_eq!(line, expected);
            let Some(response) = control(n) else {
                process.kill().unwrap();
                process.wait().unwrap();
                return Value::Null;
            };
            if response.is_empty() {
                parent.shutdown(std::net::Shutdown::Write).unwrap();
            } else {
                writeln!(&parent, "{response}").unwrap();
            }
        }
        let out = process.wait_with_output().unwrap();
        assert!(out.status.success());
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result.as_object().unwrap().len(), 3, "{result}");
        assert!(result["state"].is_string() && result["reason"].is_string());
        assert!(result["refs"].is_array());
        if result["state"] != "done" {
            assert_eq!(result["refs"], json!([]));
        }
        result
    }

    fn run(&self, frame: &Value, state: &str) -> Value {
        let reply = self.launch(frame, |_| Some(frame["revision"].to_string()));
        assert_eq!(reply["state"], state, "{reply}");
        reply["refs"].clone()
    }

    fn run_as(&self, role: &Role, frame: &Value, state: &str) -> String {
        let reply = self.launch_as(role, frame, |_| Some(frame["revision"].to_string()));
        assert_eq!(reply["state"], state, "{reply}");
        reply["reason"].as_str().unwrap().to_owned()
    }

    fn reason(&self, frame: &Value, state: &str) -> String {
        let reply = self.launch(frame, |_| Some(frame["revision"].to_string()));
        assert_eq!(reply["state"], state, "{reply}");
        reply["reason"].as_str().unwrap().to_owned()
    }
}

/// Both answers and no outbox: nothing to consume, and nothing is made in the box.
fn no_outbox(f: &BoxTest) {
    let out = f.root.join("BUS-OUTBOX");
    fs::remove_dir(&out).unwrap();
    fs::write(f.root.join("draft"), "a").unwrap();
    fs::write(f.root.join("answer"), "b").unwrap();
    assert_eq!(f.run(&f.frame(true), "done"), json!([]));
    assert!(!out.exists());
    // An outbox that is a symlink is refused, never followed.
    let elsewhere = f.machine.folder().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("01-task.json"), NORTH).unwrap();
    symlink(&elsewhere, &out).unwrap();
    let reason = f.reason(&f.frame(true), "refused");
    assert_eq!(reason, "BUS-OUTBOX is a symlink and is never followed");
    assert_eq!(
        fs::read_to_string(elsewhere.join("01-task.json")).unwrap(),
        NORTH
    );
    assert!(f.inputs().is_empty());
    fs::remove_file(&out).unwrap();
    fs::remove_file(f.root.join("draft")).unwrap();
    fs::remove_file(f.root.join("answer")).unwrap();
    fs::create_dir(&out).unwrap();
}

/// A source that is not the lead's current bus-turn at the place, or the wrong view: refused.
fn unbound(f: &BoxTest, frame: &Value) {
    let (room, input) = (place(b"room"), place(b"input"));
    let mut wrong_root = f.turn(true);
    wrong_root["root"] = json!(f.machine.folder());
    let by_owner = f.owner_at(room, "notes.create", note_args("bus-turn", f.turn(true)));
    let sources = [
        json!({"note":by_owner["note"],"pin":by_owner["pin"]}),
        f.create(&f.lead, room, "unrelated", f.turn(true)),
        f.create(&f.lead, room, "bus-turn", wrong_root),
        f.create(&f.lead, input, "bus-turn", f.turn(true)),
    ];
    let reasons = [
        "the bus-turn note has another writer",
        "not a bus-turn observation",
        "the bus-turn's root does not match",
        "a named note is not shown at its place",
    ];
    for (source, why) in sources.iter().zip(reasons) {
        let mut bad = frame.clone();
        bad["source"] = source["note"].clone();
        bad["revision"] = source["pin"].clone();
        let reason = f.reason(&bad, "refused");
        assert!(reason.starts_with(why), "{reason}");
    }
    let mut stale = frame.clone();
    stale["revision"] = sources[2]["pin"].clone();
    let reason = f.reason(&stale, "refused");
    assert_eq!(reason, "the bus-turn note's pin is not current");
    // One role per launch: only the lead's own view posts the lead's outbox.
    let reason = f.run_as(&f.receiver, frame, "refused");
    assert_eq!(reason, "after runs in the lead's view");
}

/// Stop, EOF, a malformed or overlong reply, or another revision: each releases nothing.
fn released_nothing(f: &BoxTest, frame: &Value) {
    let journal = f.machine.folder().join("journal");
    let planned = Cell::new(false);
    let stop = f.launch(frame, |_| {
        // Plan before write: at its release request the private journal names the file.
        let plan: String = fs::read_dir(&journal)
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();
        planned.set(plan.contains("01-task.json"));
        Some("stop".into())
    });
    assert_eq!(stop["state"], "waiting");
    assert!(planned.get());
    let long = format!("\"{}\"", "0".repeat(5000));
    for reply in ["", "{bad", "null", "\"stop\"", "\"another\"", long.as_str()] {
        let stopped = f.launch(frame, |_| Some(reply.into()));
        assert_eq!(stopped["state"], "waiting", "{reply}");
    }
    assert!(f.inputs().is_empty());
}

fn outbox(f: &mut BoxTest) {
    let out = f.root.join("BUS-OUTBOX");
    let secret = f.machine.folder().join("secret.json");
    fs::write(&secret, SECRET).unwrap();
    for (name, text) in [
        ("01-task.json", NORTH),
        ("03-message.json", DESK),
        ("04-forged.json", FORGED),
        ("05-later.json", LATER),
        ("notes.txt", "not a request"),
    ] {
        fs::write(out.join(name), text).unwrap();
    }
    symlink(&secret, out.join("02-link.json")).unwrap();
    let frame = f.frame(true);
    // Partial answers stop: one answer file, or a turn that is not clean, consumes nothing.
    fs::write(f.root.join("draft"), "a").unwrap();
    assert_eq!(f.reason(&frame, "waiting"), "an answer file is not present");
    fs::write(f.root.join("answer"), "b").unwrap();
    f.run(&f.frame(false), "waiting");
    // A changed roster is refused.
    for (key, value) in [
        ("session", json!("s2")),
        ("root", json!(f.machine.folder())),
    ] {
        let kept = std::mem::replace(&mut f.profile["roster"][key], value);
        f.run(&frame, "refused");
        f.profile["roster"][key] = kept;
    }
    unbound(f, &frame);
    released_nothing(f, &frame);
    assert!(out.join("01-task.json").is_file() && out.join("02-link.json").is_symlink());

    // Killed at its second release: the first input is posted once; relaunches go on.
    let crash = f.launch(&frame, |n| (n == 0).then(|| frame["revision"].to_string()));
    assert!(crash.is_null());
    let north = json!({"id":"req-1","kind":"task","to":"north","title":"Count",
        "text":"count the beans","part":1,"parts":1});
    assert_eq!(f.inputs(), [north.clone()]);
    f.run(&frame, "waiting");
    f.run(&frame, "waiting");
    let inputs = f.inputs();
    assert_eq!(inputs.len(), 2);
    let desk = &inputs[0];
    assert_eq!(inputs[1], north);
    assert!(desk["id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(desk["kind"], "message");
    assert_eq!(desk["to"], "desk");
    assert_eq!(desk["thread"], "t-7");
    assert_eq!(desk["re"], "p-3");
    assert_eq!(desk["text"], "the answer is two");
    assert_eq!(
        (desk["part"].clone(), desk["parts"].clone()),
        (json!(1), json!(1))
    );
    // The symlink and the forged stamp get a rule line only; the overflow waits its turn.
    assert!(fs::symlink_metadata(out.join("02-link.json")).is_err());
    assert_eq!(fs::read_to_string(&secret).unwrap(), SECRET);
    for name in ["02-link.json", "04-forged.json"] {
        let rule = fs::read_to_string(out.join("refused").join(name)).unwrap();
        assert_eq!(rule.lines().count(), 1, "{rule}");
        assert!(
            !rule.contains("secret") && !rule.contains("by hand"),
            "{rule}"
        );
        assert!(!out.join(name).exists());
    }
    for name in [
        "01-task.json",
        "03-message.json",
        "05-later.json",
        "notes.txt",
    ] {
        assert!(out.join(name).is_file(), "{name}");
    }
    assert!(!out.join("sent").exists());
    // The input stays private until the broker approves it: the receiver cannot read it.
    let listed = f.call(
        &f.broker,
        place(b"input"),
        "notes.list",
        json!({"tag":"bus-in"}),
    );
    for meta in listed.as_array().unwrap() {
        let args = json!({"note":meta["note"]});
        let reply = f.call_raw(&f.receiver, place(b"input"), "notes.brief.view", args);
        assert!(reply.get("result").is_none(), "{reply}");
    }
    reconcile(f, &frame, desk["id"].clone());
}

/// Only the broker's pinned decision moves a request, never its disappearance.
fn reconcile(f: &BoxTest, frame: &Value, desk: Value) {
    let out = f.root.join("BUS-OUTBOX");
    fs::remove_file(out.join("01-task.json")).unwrap();
    f.run(frame, "waiting");
    assert!(!out.join("sent").exists());
    let mut frame = frame.clone();
    let approved = f.delivery(1, "sent", &json!("req-1"));
    let by_lead = f.event(1, "sent", &json!("req-1"));
    let forged = f.create(&f.lead, place(b"delivery"), "bus-delivery", by_lead);
    let stale = json!({"note":approved["note"],"pin":frame["revision"]});
    let reasons = [
        "the bus-delivery note has another writer",
        "the bus-delivery note's pin is not current",
    ];
    for (bad, why) in [forged, stale].into_iter().zip(reasons) {
        frame["input"]["deliveries"] = json!([bad]);
        assert_eq!(f.reason(&frame, "refused"), why);
    }
    assert!(!out.join("sent").exists());
    let mut refusal = f.event(2, "refused", &desk);
    refusal["text"] = json!("unknown bus name\nprivate diagnostics");
    let refused = f.create(&f.broker, place(b"delivery"), "bus-delivery", refusal);
    frame["input"]["deliveries"] = json!([approved, refused]);
    let refs = f.run(&frame, "done").to_string();
    let receipt = fs::read_to_string(out.join("sent/01-task.json")).unwrap();
    assert!(receipt.contains("thread: job-4") && receipt.contains("part: 1 of 1"));
    assert!(receipt.contains("count the beans"), "{receipt}");
    let rule = fs::read_to_string(out.join("refused/03-message.json")).unwrap();
    assert_eq!(rule, "unknown bus name\n");
    assert!(!out.join("03-message.json").exists());
    assert!(refs.contains("sent/01-task.json") && refs.contains("refused/03-message.json"));
    // A relaunch for the same source is the same batch, not a new one.
    let kept = fs::read(out.join("sent/01-task.json")).unwrap();
    assert_eq!(f.run(&frame, "done"), json!([]));
    assert_eq!(fs::read(out.join("sent/01-task.json")).unwrap(), kept);
    assert!(out.join("05-later.json").is_file());
    assert_eq!(f.inputs().len(), 2);
    // The next turn takes the request that waited.
    let mut next = f.frame(true);
    f.run(&next, "waiting");
    let inputs = f.inputs();
    let later = inputs.iter().find(|input| input["to"] == "south").unwrap();
    next["input"]["deliveries"] = json!([f.delivery(3, "sent", &later["id"])]);
    f.run(&next, "done");
    assert!(out.join("sent/05-later.json").is_file() && !out.join("05-later.json").exists());
    assert!(out.join("notes.txt").is_file());
}

/// Deliveries that are not the broker's pinned word to the lead refuse the whole frame.
fn invalid_deliveries(f: &BoxTest, frame: &mut Value) {
    let at = place(b"delivery");
    let body = f.event(20, "message", &Value::Null);
    let mut elsewhere = body.clone();
    elsewhere["to"] = f.receiver.id.clone();
    let mut part = body.clone();
    part["part"] = json!(2);
    let good = f.delivery(21, "message", &Value::Null);
    let bad = [
        f.create(&f.lead, at, "bus-delivery", body),
        f.create(&f.broker, at, "bus-delivery", elsewhere),
        f.create(&f.broker, at, "bus-delivery", part),
        json!({"note":good["note"],"pin":frame["revision"]}),
    ];
    let reasons = [
        "the bus-delivery note has another writer",
        "a delivery is not to the lead",
        "a delivery's part is not one-based within its parts",
        "the bus-delivery note's pin is not current",
    ];
    for (bad, why) in bad.into_iter().zip(reasons) {
        frame["input"]["deliveries"] = json!([good.clone(), bad]);
        assert_eq!(f.reason(frame, "refused"), why);
    }
    // One role per launch: the lead's own view never files or wakes for itself.
    frame["input"]["deliveries"] = json!([good]);
    let reason = f.run_as(&f.lead, frame, "refused");
    assert_eq!(reason, "tick and before run in the receiver's view");
    assert!(!f.root.join("INBOX-FROM-THE-BUS").exists());
    assert!(f.turns().is_empty());
}

fn inbox(f: &mut BoxTest) {
    let mut frame = f.frame(true);
    frame["phase"] = json!("tick");
    invalid_deliveries(f, &mut frame);
    let events: Vec<Value> = ["claim", "result", "decline", "message"]
        .into_iter()
        .zip(3..)
        .map(|(kind, order)| f.delivery(order, kind, &Value::Null))
        .collect();
    // A claim is never filed as an answer.
    frame["input"]["deliveries"] = json!([events[0]]);
    f.run(&frame, "done");
    assert!(!f.root.join("INBOX-FROM-THE-BUS").exists());
    // A stop after the first filing releases nothing more.
    frame["input"]["deliveries"] = json!(events);
    let stopped = f.launch(&frame, |n| {
        Some(if n == 0 {
            frame["revision"].to_string()
        } else {
            "stop".into()
        })
    });
    assert_eq!(stopped["state"], "waiting");
    assert_eq!(files(&f.root).len(), 1);
    f.run(&frame, "done");
    let first = files(&f.root);
    assert_eq!(first.len(), 3);
    for (kind, order) in [("result", 4), ("decline", 5), ("message", 6)] {
        let words = said(kind, order);
        let holding = first
            .iter()
            .filter(|file| String::from_utf8_lossy(&file.4).contains(&words));
        assert_eq!(holding.count(), 1, "{words}");
    }
    assert!(
        !first
            .iter()
            .any(|file| String::from_utf8_lossy(&file.4).contains("claim"))
    );
    // Not due yet: 1000 - 900 seconds is under the gap of two minutes.
    assert!(f.turns().is_empty());
    // A replay files nothing again: the same bytes, inode and mtime.
    f.run(&frame, "done");
    assert_eq!(files(&f.root), first);
    wakes(f, &mut frame, &first);
    kit(f, &mut frame);
    // seat: null files only and never wakes anyone.
    f.profile["roster"]["seat"] = Value::Null;
    frame["phase"] = json!("tick");
    frame["input"]["now"] = json!(5000);
    frame["input"]["deliveries"] = json!([f.delivery(8, "result", &Value::Null)]);
    f.run(&frame, "done");
    assert_eq!(files(&f.root).len(), 5);
    frame["input"]["now"] = json!(9000);
    frame["input"]["deliveries"] = json!([]);
    f.run(&frame, "done");
    frame["phase"] = json!("before");
    f.run(&frame, "done");
    assert_eq!(f.turns().len(), 2);
    // A replay never files twice, even after the lead has read an entry away.
    let kept = files(&f.root);
    fs::remove_file(f.root.join("INBOX-FROM-THE-BUS").join(&kept[0].0)).unwrap();
    frame["phase"] = json!("tick");
    frame["input"]["deliveries"] = json!(events);
    f.run(&frame, "done");
    assert_eq!(files(&f.root), kept[1..]);
}

/// One due, unaddressed summary per gap cites every pending file and no delivery's words.
fn wakes(f: &BoxTest, frame: &mut Value, first: &[Entry]) {
    frame["input"]["deliveries"] = json!([]);
    frame["input"]["now"] = json!(1020);
    f.run(frame, "done");
    let turns = f.turns();
    assert_eq!(turns.len(), 1);
    let summary = text_of(&turns[0]);
    assert_eq!(turns[0]["row"]["addressed_to"], json!([]));
    assert_eq!(turns[0]["row"]["author"], f.receiver.id);
    assert!(
        first.iter().all(|file| summary.contains(&file.0)),
        "{summary}"
    );
    assert!(!summary.contains("do not run"));
    // Within the gap a new file waits; the next due summary cites it alone.
    frame["input"]["deliveries"] = json!([f.delivery(7, "message", &Value::Null)]);
    frame["input"]["now"] = json!(1100);
    f.run(frame, "done");
    assert_eq!(f.turns().len(), 1);
    frame["input"]["deliveries"] = json!([]);
    frame["input"]["now"] = json!(1140);
    let held = f.launch(frame, |_| Some("stop".into()));
    assert_eq!(held["state"], "waiting");
    assert_eq!(f.turns().len(), 1);
    f.run(frame, "done");
    let turns = f.turns();
    assert_eq!(turns.len(), 2);
    assert!(
        turns
            .iter()
            .all(|turn| turn["row"]["addressed_to"] == json!([]))
    );
    let all = files(&f.root);
    assert_eq!(all.len(), 4);
    let new = all.iter().find(|file| !first.contains(file)).unwrap();
    let texts: Vec<String> = turns.iter().map(text_of).collect();
    let later: Vec<&String> = texts.iter().filter(|text| text.contains(&new.0)).collect();
    assert_eq!(later.len(), 1);
    assert!(first.iter().all(|file| !later[0].contains(&file.0)));
}

/// `before` hands the next turn its new paths and posting outcomes, in refs and TURN.md.
fn kit(f: &BoxTest, frame: &mut Value) {
    frame["phase"] = json!("before");
    let refs = f.run(frame, "done");
    assert_eq!(f.run(frame, "done"), refs);
    let refs = refs.to_string();
    let kit = fs::read_to_string(f.root.join("TURN.md")).unwrap();
    for file in files(&f.root) {
        assert!(
            refs.contains(&file.0) && kit.contains(&file.0),
            "{}",
            file.0
        );
    }
    for outcome in [
        "sent/01-task.json",
        "refused/03-message.json",
        "sent/05-later.json",
    ] {
        assert!(refs.contains(outcome) && kit.contains(outcome), "{outcome}");
    }
    assert!(
        kit.contains("job-4") && kit.contains("unknown bus name"),
        "{kit}"
    );
    assert!(!kit.contains("private diagnostics") && !kit.contains("do not run"));
    assert!(!kit.contains("count the beans") && !refs.contains("count the beans"));
}

#[test]
fn kit_piece() {
    BoxTest::new().serve(|f| {
        no_outbox(f);
        outbox(f);
        inbox(f);
    });
}

const EAST: &str = r#"{"id":"req-6","kind":"task","to":"east","text":"sort the beans"}"#;

fn ready_answers(f: &BoxTest) {
    fs::write(f.root.join("draft"), "a").unwrap();
    fs::write(f.root.join("answer"), "b").unwrap();
}

fn assert_dir_absent_or_empty(path: &Path) {
    if path.exists() {
        assert!(
            fs::read_dir(path).unwrap().next().is_none(),
            "expected empty dir: {path:?}"
        );
    }
}

fn journal_text(f: &BoxTest) -> String {
    let journal = f.machine.folder().join("journal");
    if !journal.exists() {
        return String::new();
    }
    fs::read_dir(&journal)
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect()
}

fn waiting_lines(turn_md: &str) -> Vec<&str> {
    let mut lines = turn_md.lines();
    if !lines.any(|line| line == "Waiting:") {
        return Vec::new();
    }
    lines
        .take_while(|line| !line.is_empty())
        .filter(|line| line.starts_with("- "))
        .collect()
}

fn run_before_turn(f: &BoxTest) -> String {
    let mut frame = f.frame(true);
    frame["phase"] = json!("before");
    f.run(&frame, "done");
    fs::read_to_string(f.root.join("TURN.md")).unwrap()
}

fn launch_denied(f: &BoxTest, frame: &Value, reply: &str) {
    let asks = Cell::new(0usize);
    let result = f.launch(frame, |_| {
        asks.set(asks.get() + 1);
        Some(reply.into())
    });
    assert_eq!(result["state"], "waiting", "{reply}: {result}");
    assert_eq!(result["refs"], json!([]));
    assert_eq!(asks.get(), 1, "expected one go request for reply {reply:?}");
}

#[test]
fn finish_reconciliation_requires_release() {
    BoxTest::new().serve(|f| {
        ready_answers(f);
        let out = f.root.join("BUS-OUTBOX");
        fs::write(out.join("01-task.json"), NORTH).unwrap();

        let mut frame = f.frame(true);
        f.run(&frame, "waiting");
        assert_eq!(f.inputs().len(), 1);

        let approved = f.delivery(1, "sent", &json!("req-1"));
        frame["input"]["deliveries"] = json!([approved]);

        for reply in ["stop", "\"changed-rev\"", "{bad", ""] {
            launch_denied(f, &frame, reply);
            assert_dir_absent_or_empty(&out.join("sent"));
            assert!(out.join("01-task.json").is_file(), "{reply}");
            assert!(!journal_text(f).contains("\"receipt\""), "{reply}");
        }

        let refs = f.run(&frame, "done");
        let sent_path = out.join("sent/01-task.json");
        assert!(sent_path.is_file());
        assert!(!out.join("01-task.json").exists());
        assert!(journal_text(f).contains("\"receipt\""));
        assert!(
            refs.as_array()
                .unwrap()
                .iter()
                .any(|entry| entry == &json!(sent_path)),
            "{refs}"
        );
    });
}

#[test]
fn local_refusal_requires_release() {
    // Subcase A: symlink sorting before a valid request must not mutate outbox on denied release.
    BoxTest::new().serve(|f| {
        ready_answers(f);
        let out = f.root.join("BUS-OUTBOX");
        let secret = f.machine.folder().join("secret.json");
        fs::write(&secret, SECRET).unwrap();
        symlink(&secret, out.join("00-link.json")).unwrap();
        fs::write(out.join("01-task.json"), NORTH).unwrap();

        let frame = f.frame(true);
        for reply in ["stop", "\"changed-rev\"", "{bad", ""] {
            launch_denied(f, &frame, reply);
            assert!(out.join("00-link.json").is_symlink(), "{reply}");
            assert!(out.join("01-task.json").is_file(), "{reply}");
            assert_dir_absent_or_empty(&out.join("refused"));
            assert_dir_absent_or_empty(&out.join("sent"));
            assert!(f.inputs().is_empty(), "{reply}");
            assert!(!journal_text(f).contains("\"receipt\""), "{reply}");
        }

        f.run(&frame, "waiting");
        assert!(out.join("refused/00-link.json").is_file());
        assert!(fs::symlink_metadata(out.join("00-link.json")).is_err());
        assert_eq!(f.inputs().len(), 1);
    });

    // Subcase B: symlink and malformed request alone must not mutate outbox on denied release.
    BoxTest::new().serve(|f| {
        ready_answers(f);
        let out = f.root.join("BUS-OUTBOX");
        let secret = f.machine.folder().join("secret.json");
        fs::write(&secret, SECRET).unwrap();
        symlink(&secret, out.join("02-link.json")).unwrap();
        fs::write(out.join("04-forged.json"), FORGED).unwrap();

        let frame = f.frame(true);
        for reply in ["stop", "\"changed-rev\""] {
            launch_denied(f, &frame, reply);
            assert!(out.join("02-link.json").is_symlink(), "{reply}");
            assert!(out.join("04-forged.json").is_file(), "{reply}");
            assert_dir_absent_or_empty(&out.join("refused"));
            assert!(!journal_text(f).contains("\"receipt\""), "{reply}");
        }

        let refs = f.run(&frame, "done").to_string();
        assert!(out.join("refused/02-link.json").is_file());
        assert!(out.join("refused/04-forged.json").is_file());
        assert!(fs::symlink_metadata(out.join("02-link.json")).is_err());
        assert!(!out.join("04-forged.json").exists());
        assert!(refs.contains("refused/02-link.json") && refs.contains("refused/04-forged.json"));
    });
}

#[test]
fn partial_and_older_decisions_require_release() {
    BoxTest::new().serve(|f| {
        ready_answers(f);
        let out = f.root.join("BUS-OUTBOX");
        fs::write(out.join("01-task.json"), NORTH).unwrap();
        fs::write(out.join("02-task.json"), LATER).unwrap();

        let mut s1 = f.frame(true);
        f.run(&s1, "waiting");
        let inputs = f.inputs();
        assert_eq!(inputs.len(), 2);
        let south_id = inputs.iter().find(|input| input["to"] == "south").unwrap()["id"].clone();

        // Partial approval: only 01-task.json is decided while 02-task.json stays pending.
        let d1 = f.delivery(1, "sent", &json!("req-1"));
        s1["input"]["deliveries"] = json!([d1]);
        for reply in ["stop", "\"changed-rev\"", ""] {
            launch_denied(f, &s1, reply);
            assert_dir_absent_or_empty(&out.join("sent"));
            assert!(out.join("01-task.json").is_file(), "{reply}");
            assert!(out.join("02-task.json").is_file(), "{reply}");
            assert!(!journal_text(f).contains("\"receipt\""), "{reply}");
        }

        f.run(&s1, "waiting");
        assert!(out.join("sent/01-task.json").is_file());
        assert!(!out.join("01-task.json").exists());
        assert!(out.join("02-task.json").is_file());

        // Cross-turn older decided item: S2 != S1 must still acquire go S2 before mutating outbox.
        let d2 = f.delivery(2, "sent", &south_id);
        let mut s2 = f.frame(true);
        assert_ne!(s2["source"], s1["source"]);
        s2["input"]["deliveries"] = json!([d2]);
        for reply in ["stop", "\"changed-rev\"", ""] {
            launch_denied(f, &s2, reply);
            assert!(!out.join("sent/02-task.json").exists(), "{reply}");
            assert!(out.join("02-task.json").is_file(), "{reply}");
        }

        let refs = f.run(&s2, "done");
        let sent_second = out.join("sent/02-task.json");
        assert!(sent_second.is_file());
        assert!(!out.join("02-task.json").exists());
        assert!(
            refs.as_array()
                .unwrap()
                .iter()
                .any(|entry| entry == &json!(sent_second)),
            "{refs}"
        );
    });
}

#[test]
fn stopped_turn_does_not_wedge_later_turn() {
    BoxTest::new().serve(|f| {
        ready_answers(f);
        let out = f.root.join("BUS-OUTBOX");
        let secret = f.machine.folder().join("secret.json");
        fs::write(&secret, SECRET).unwrap();
        fs::write(out.join("01-task.json"), NORTH).unwrap();
        symlink(&secret, out.join("02-link.json")).unwrap();
        fs::write(out.join("03-message.json"), DESK).unwrap();
        fs::write(out.join("04-forged.json"), FORGED).unwrap();

        // Turn 1 (S1) stops before releasing any planned file.
        let s1 = f.frame(true);
        for reply in ["stop", "\"changed-rev\"", ""] {
            launch_denied(f, &s1, reply);
        }
        assert!(f.inputs().is_empty());
        assert_dir_absent_or_empty(&out.join("sent"));
        assert_dir_absent_or_empty(&out.join("refused"));
        assert!(waiting_lines(&run_before_turn(f)).is_empty());

        // Turn 2 (S2 != S1) picks up, posts, refuses, and settles every one of those files.
        let mut s2 = f.frame(true);
        assert_ne!(s2["source"], s1["source"]);
        f.run(&s2, "waiting");
        let inputs = f.inputs();
        assert_eq!(inputs.len(), 2);
        let desk_id = inputs.iter().find(|input| input["to"] == "desk").unwrap()["id"].clone();
        assert!(out.join("refused/02-link.json").is_file());
        assert!(out.join("refused/04-forged.json").is_file());
        assert!(fs::symlink_metadata(out.join("02-link.json")).is_err());
        assert!(!out.join("04-forged.json").exists());

        let d1 = f.delivery(1, "sent", &json!("req-1"));
        let d2 = f.delivery(2, "sent", &desk_id);
        s2["input"]["deliveries"] = json!([d1, d2]);
        let refs = f.run(&s2, "done").to_string();
        assert!(out.join("sent/01-task.json").is_file() && !out.join("01-task.json").exists());
        assert!(
            out.join("sent/03-message.json").is_file() && !out.join("03-message.json").exists()
        );
        assert!(refs.contains("sent/01-task.json") && refs.contains("sent/03-message.json"));

        let turn_md = run_before_turn(f);
        assert!(waiting_lines(&turn_md).is_empty(), "{turn_md}");
        for outcome in [
            "sent/01-task.json",
            "refused/02-link.json",
            "sent/03-message.json",
            "refused/04-forged.json",
        ] {
            assert!(turn_md.contains(outcome), "{outcome}: {turn_md}");
        }

        // Turn 3 (S3) posts only its first planned file, then stops before the second.
        fs::write(out.join("05-first.json"), LATER).unwrap();
        fs::write(out.join("06-second.json"), EAST).unwrap();
        let s3 = f.frame(true);
        let partial = f.launch(&s3, |n| {
            Some(if n == 0 {
                s3["revision"].to_string()
            } else {
                "stop".into()
            })
        });
        assert_eq!(partial["state"], "waiting");
        let after_s3 = f.inputs();
        assert_eq!(after_s3.len(), 3);
        let south_id = after_s3
            .iter()
            .find(|input| input["to"] == "south")
            .unwrap()["id"]
            .clone();
        let mid_turn = run_before_turn(f);
        let mid_waiting = waiting_lines(&mid_turn);
        assert_eq!(mid_waiting.len(), 1, "{mid_turn}");
        assert!(mid_waiting[0].contains("05-first.json"), "{mid_turn}");
        assert!(!mid_waiting[0].contains("06-second.json"), "{mid_turn}");

        // Turn 4 (S4 != S3) picks up the unreleased second file without re-posting the first.
        let mut s4 = f.frame(true);
        assert_ne!(s4["source"], s3["source"]);
        f.run(&s4, "waiting");
        assert_eq!(f.inputs().len(), 4);

        let d3 = f.delivery(3, "sent", &south_id);
        let d4 = f.delivery(4, "sent", &json!("req-6"));
        s4["input"]["deliveries"] = json!([d3, d4]);
        let refs = f.run(&s4, "done").to_string();
        assert!(out.join("sent/05-first.json").is_file() && !out.join("05-first.json").exists());
        assert!(out.join("sent/06-second.json").is_file() && !out.join("06-second.json").exists());
        assert!(refs.contains("sent/05-first.json") && refs.contains("sent/06-second.json"));
        let turn_md = run_before_turn(f);
        assert!(waiting_lines(&turn_md).is_empty(), "{turn_md}");
    });
}
