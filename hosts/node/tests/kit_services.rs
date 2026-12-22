//! The receiver behind the clock's own exchange: a real vault and a real clock, the linked program
//! behind a script that logs each call, and stand-in services that sign under their own keys what a
//! synthetic provider told them. Nothing here calls a provider.
#![cfg(target_os = "linux")]
use core_base::fingerprint::{Id, Purpose};
use host_node::clock::handoff::{Binding, Fault, Reply, Request, Status};
use host_node::door::{self, OwnKey};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tempfile::TempDir;

const LIMIT: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);
const HOUR: u64 = 3_600_000;
const COMPANY: &str = "P";
const BRIEF: &str = "A maple leaf on blue";
const KINDS: [&str; 3] = ["fetch", "queue-order", "picture"];
/// Every verb the receiver may call. One of them writes: the handoff note.
const VERBS: [&str; 6] = [
    "talk.read.place_asks",
    "notes.brief.view",
    "memory.read_row",
    "grant.show",
    "notes.list",
    "notes.create",
];

fn id(v: &Value) -> Id {
    serde_json::from_value(v.clone()).unwrap()
}
fn tag(label: &str) -> Id {
    Id::of(Purpose::new("test.services"), &[label.as_bytes()])
}
fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.unwrap().as_millis() as u64
}
fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap_or_else(|| panic!("no list: {v}"))
}
fn write(path: &Path, text: &str, mode: u32) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}
fn linked() -> PathBuf {
    std::env::var_os("M1_PROGRAM")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron"))
}
fn program(root: &Path) -> Command {
    let mut cmd = Command::new(linked());
    cmd.env_clear()
        .env("HOME", root.join("home"))
        .env("TMPDIR", root)
        .env("PATH", "/usr/bin:/bin")
        .env("M1_CONFIG", "/dev/null");
    cmd
}
fn run(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}
fn alive(child: &mut Child) {
    if let Some(status) = child.try_wait().unwrap() {
        let mut text = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            stderr.read_to_string(&mut text).unwrap();
        }
        panic!("child exited early: {status}: {text}");
    }
}
fn holder(who: Id) -> Value {
    json!({"kind":"Person","id":who})
}
fn note(title: &str, text: &str, tags: Value, about: Value) -> Value {
    json!({"kind":"observation","title":title,"text":text,"tags":tags,"about":about,
        "source":"Observed",
        "overrides":{},"written_from":[],"origin":null})
}

fn brief(text: &str) -> Value {
    note("brief", text, json!([]), json!([]))
}

struct Home {
    root: TempDir,
    owner: PathBuf,
    seats: PathBuf,
    server: Child,
    status: Value,
    /// The Owner.
    first: Id,
    place: Value,
    room: Value,
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = door::ask(&self.owner, "stop", &json!({}));
        let _ = self.server.wait();
    }
}
impl Home {
    fn start() -> Self {
        // Every socket path must fit in sockaddr_un, whatever TMPDIR the runner sets.
        let root = tempfile::Builder::new()
            .prefix("kit-")
            .tempdir_in("/tmp")
            .unwrap();
        let d = root.path();
        let private = || fs::Permissions::from_mode(0o700);
        fs::set_permissions(d, private()).unwrap();
        for name in ["home", "new", "state"] {
            fs::create_dir(d.join(name)).unwrap();
            fs::set_permissions(d.join(name), private()).unwrap();
        }
        let (data, keys, seats) = (d.join("data"), d.join("keys"), d.join("seats"));
        run(program(d)
            .arg("make")
            .args([&data, &keys])
            .args(["--first-person", "Robin"]));
        let owner = door::door_in(&keys);
        let mut server = program(d)
            .arg("run")
            .args([&data, &keys])
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while UnixStream::connect(&seats).is_err() || UnixStream::connect(&owner).is_err() {
            alive(&mut server);
            assert!(start.elapsed() < LIMIT);
            thread::sleep(POLL);
        }
        let status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        let mut h = Self {
            root,
            owner,
            seats,
            server,
            status,
            first: tag("unread"),
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            room: Value::Null,
        };
        let read = h.owner_call("vault.read", Value::Null, &Value::Null);
        h.first = id(&read["receipt"]["actor"]["id"]);
        for pack in ["notes", "talk"] {
            run(program(h.root.path())
                .args(["install", pack])
                .env(door::DOOR_VAR, &h.owner));
        }
        h.room = h.at("scope.make_room", Value::Null);
        h
    }
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }
    fn owner_call(&self, verb: &str, args: Value, place: &Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":place,"call":door::fresh_name()});
        let call = || door::ask(&self.owner, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.at("checkin.open_asks", Value::Null);
            let [ask] = list(&asks) else { panic!("{asks}") };
            let yes = json!({"ask":ask["ask"],"effect":ask["effect"],
                "reply":"ApproveOnce","proof":"ConfirmByHand"});
            self.at("checkin.answer", yes);
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < LIMIT, "{reply}");
                thread::sleep(POLL);
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].take()
    }
    fn at(&self, verb: &str, args: Value) -> Value {
        self.owner_call(verb, args, &self.place)["output"].take()
    }
    fn mode(&self, label: &str, about: Value, whom: Value, mode: &str) {
        let author = json!({"PolicyHolder":self.first});
        let row = json!({"id":tag(label),"about":about,"at":"Vault","whom":whom,
            "mode":mode,"author":author});
        self.owner_call("checkin.write_mode_row", json!({"Put":row}), &Value::Null);
    }
    /// Every note this person writes from now on waits for someone's word.
    fn hold_the_notes_of(&self, who: Id) {
        let about = json!({"Effect":"notes.rows"});
        self.mode("held", about, json!({"Person":who}), "AlwaysAsk");
    }
    fn give(&self, who: Id, place: &Value, powers: &[&str], kind: Value, most: Value) -> Id {
        let args = json!({"holder":holder(who),"powers":powers,"role":null,"reach":{"At":place},
            "kind":kind,"line_maxima":most,"widens":null});
        let given = self.owner_call("grant.give", args, &Value::Null);
        let row = list(&given["receipt"]["changed"])
            .iter()
            .find(|c| c["table"] == "grant.grant")
            .unwrap();
        Id::from_stored(&serde_json::from_value::<Vec<u8>>(row["key"].clone()).unwrap()).unwrap()
    }
    fn member(&self, who: Id, place: &Value) {
        let args = json!({"holder":holder(who),"role":"member","reach":{"At":place}});
        self.at("grant.give_role", args);
    }
    /// A key folder: the clock wants the lead's and the carrier's named after the company.
    fn key(&self, seat: &str) -> PathBuf {
        match seat {
            "lead" | "carrier" => self.path(&format!("{seat}-{COMPANY}")),
            _ => self.path(seat),
        }
    }
    fn seat(&self, label: &str) -> Id {
        let invite = self.at(
            "people.invite",
            json!({"kind":"Agent","label":label,"lasts":86_400_000,
            "by_link":false,"asks_account":false}),
        );
        let who = id(&invite["person"]);
        self.at("people.accept", json!({"invitation":invite["invitation"]}));
        let machine = json!({"agent":who,"machine":self.status["machine"],"moved_from":null});
        self.at("machine.name_agent", machine);
        let key = OwnKey::make(&self.key(label)).unwrap();
        let vault = serde_json::from_value(self.status["vault"].clone()).unwrap();
        let person = serde_json::from_value(json!(who)).unwrap();
        self.at("people.enrol_key", json!(key.enrol_args(vault, person)));
        who
    }
    fn in_room(&self, who: Id) {
        let args = json!({"room":self.room,"who":who,"history":"Full","role":null});
        self.at("scope.add_to_room", args);
    }
    fn by(&self, seat: &str, place: &Value, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.key(seat)).unwrap();
        let params = json!({"verb":verb,"place":place,"args":args}).to_string();
        let (mut reply, _) = door::call_as(&self.seats, &key, &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{seat} {verb}: {reply}");
        reply["result"]["output"].take()
    }
}

/// A process that dies with the test, or by `stop`.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A named service on the far side of one private place.
struct Desk {
    seat: &'static str,
    person: Id,
    place: Value,
    /// The Grants it was given to run operations under.
    grants: RefCell<Vec<Id>>,
    /// The effects its synthetic provider was asked for, by receipt.
    ran: RefCell<Vec<Id>>,
}
impl Desk {
    fn open(h: &Home, receiver: Id, seat: &'static str) -> Self {
        let person = h.seat(seat);
        let place: Value = serde_json::from_str(&door::new_world_place()).unwrap();
        for who in [receiver, person] {
            h.member(who, &place);
        }
        Self {
            seat,
            person,
            place,
            grants: Default::default(),
            ran: Default::default(),
        }
    }
    fn hold(&self, h: &Home, power: &str, kind: Value, most: Value) {
        let grant = h.give(self.person, &self.place, &[power], kind, most);
        self.grants.borrow_mut().push(grant);
    }
    fn line(&self, h: &Home, class: &str, unit: &str) -> Id {
        let spec = json!({"payer":h.first,"unit":{"class":class,"name":unit},
            "place":self.place,"issuer":null});
        id(&h.owner_call("line.open", spec, &Value::Null)["output"])
    }
    /// Every handoff in this place, read under the service's own key.
    fn handoffs(&self, h: &Home) -> Vec<Value> {
        let query = json!({"kind":null,"tag":"service-handoff","about":null,"count":null});
        let notes = h.by(self.seat, &self.place, "notes.list", query);
        let view = |n: &Value| {
            let args = json!({"note":n["note"]});
            h.by(self.seat, &self.place, "notes.brief.view", args)
        };
        list(&notes).iter().map(view).collect()
    }
    fn handoff(&self, h: &Home, receipt: Id) -> Option<(Value, Value)> {
        let all = self.handoffs(h);
        let mut own = all.iter().filter_map(|view| {
            let said: Value = serde_json::from_str(view["text"].as_str().unwrap()).unwrap();
            (said["receipt"] == json!(receipt)).then(|| (view["note"].clone(), said))
        });
        let first = own.next();
        assert!(own.next().is_none(), "two handoffs of one receipt");
        first
    }
    /// The service runs one effect, only after it has read that its own Grant covers it, and signs.
    fn work(&self, h: &Home, receipt: Id, spent: u64, answer: &str) -> Value {
        let (note, said) = self.handoff(h, receipt).expect("a handoff");
        let shown = h.by(self.seat, &self.place, "grant.show", Value::Null);
        let grant = list(&shown["grants"])
            .iter()
            .find(|entry| entry[0]["id"] == said["grant"])
            .expect("its own Grant");
        assert_eq!(grant[1], "Standing");
        assert_eq!(grant[0]["holder"], holder(self.person));
        assert!(!self.ran.borrow().contains(&receipt), "ran twice");
        self.ran.borrow_mut().push(receipt);
        let terms = &said["terms"];
        json!({"receipt":receipt,"handoff":{"note":note["note"],"pin":note["pin"]},
            "grant":said["grant"],"account":terms["account"],"line":terms["charge"]["line"],
            "spent":spent,"status":"Done","text":answer})
    }
    fn sign(&self, h: &Home, completion: &Value) -> Id {
        let about = json!([completion["handoff"]["note"]]);
        let args = note("completion", &completion.to_string(), json!([]), about);
        id(&h.by(self.seat, &self.place, "notes.create", args)["note"])
    }
}

struct Lab {
    serve: Option<Running>,
    clock: Option<Running>,
    profile: Value,
    lead: Id,
    carrier: Id,
    library: Desk,
    queue: Desk,
    studio: Desk,
    h: Home,
}
impl Lab {
    fn new() -> Self {
        let h = Home::start();
        let class = json!({"Class":"checkin.class.reversible_work"});
        h.mode("policy", class, json!("Everyone"), "NeverAsk");
        let [lead, carrier, receiver] = ["lead", "carrier", "receiver"].map(|seat| h.seat(seat));
        for who in [lead, carrier, receiver] {
            h.in_room(who);
        }
        h.member(lead, &h.place);
        let ordinary = || json!("Ordinary");
        let clock = [
            "talk.wake.read",
            "talk.wake.take",
            "talk.read.place_asks",
            "talk.turn.job_end",
            "talk.turn.carry_answer",
        ];
        h.give(carrier, &h.place, &clock, ordinary(), json!({}));
        let own = [
            "talk.turn.post",
            "talk.read.place_asks",
            "notes.brief.view",
            "memory.read",
        ];
        h.give(receiver, &h.place, &own, ordinary(), json!({}));

        let [library, queue, studio] =
            ["library", "queue", "studio"].map(|s| Desk::open(&h, receiver, s));
        let ends = now() + HOUR;
        let credit = library.line(&h, "Credit", "search");
        let delegate = json!({"Delegate":{"ends":ends}});
        library.hold(&h, "web.search", delegate, json!({credit.to_hex():3}));
        let seconds = queue.line(&h, "ComputeSeconds", "second");
        let permit = json!({"ComputePermit":{"ends":ends}});
        queue.hold(&h, "gpu.order.place", permit, json!({seconds.to_hex():600}));
        studio.hold(&h, "artifacts.file", ordinary(), json!({}));

        let terms = |desk: &Desk, power: &str, account: &str, charge: Value| {
            json!({"service":desk.person,"exchange":desk.place,"power":power,
                "account":account,"charge":charge})
        };
        let approve = |terms: Value, share: usize, allows: Value| {
            json!({"terms":terms,"expires":ends,"share":share,
                "stopped":false,"allows":allows})
        };
        let line = |line: Id, price: u64| json!({"line":line,"price":price});
        let docs = terms(&library, "web.fetch", "library", Value::Null);
        let research = terms(&library, "web.search", "library", line(credit, 3));
        let order = terms(&queue, "gpu.order.place", "lab-east", line(seconds, 600));
        let picture = terms(&studio, "artifacts.file", "studio", Value::Null);
        let services = json!({
            "docs":approve(docs, 9, json!({"sources":["https://docs.example.org/std/"]})),
            "research":approve(research, 2, json!({"operations":["survey"]})),
            "queue-order":approve(order, 9, json!({"workloads":{"leaf-count":["trays"]},
                "cards":{"card-7":ends,"card-8":1},"wait_ms":HOUR,"store":"hub://lab/"})),
            "picture":approve(picture, 9, json!({"approver":h.first,"targets":["boards/"]})),
        });
        let profile = json!({"vault":h.status["vault"],"place":h.place,"room":h.room,
            "person":receiver,"roster":[{"lead":lead,"carrier":carrier}],
            "socket":h.path("receiver.sock"),"state":h.path("state"),
            "deny":["private-key","clé privée","\"sealed\"","C:\\sealed","KEY\nBODY"],
            "services":services});
        let mut l = Self {
            serve: None,
            clock: None,
            profile,
            lead,
            carrier,
            library,
            queue,
            studio,
            h,
        };
        l.wrap();
        l.set(&l.profile);
        l.route(receiver);
        l.serve();
        l.clock_profile(receiver);
        l
    }
    /// The program the receiver runs: it logs each call. While `lost` names a verb, that call's
    /// answer is lost, after the call has landed or, with `unsent`, before it was made.
    fn wrap(&self) {
        let [log, lost, unsent] =
            ["calls", "lost", "unsent"].map(|f| self.h.path(f).display().to_string());
        let real = linked().canonicalize().unwrap();
        let real = real.display();
        let lines = [
            "#!/bin/sh".to_owned(),
            format!("printf '%s\\n' \"$4\" >> '{log}'"),
            format!("[ -s '{lost}' ] && read -r verb < '{lost}'"),
            "if [ \"$4\" = \"$verb\" ]".to_owned(),
            "then".to_owned(),
            format!("  [ -e '{unsent}' ] || '{real}' \"$@\" > /dev/null 2>&1"),
            "  exit 1".to_owned(),
            "fi".to_owned(),
            format!("exec '{real}' \"$@\""),
        ];
        let script = lines.join("\n") + "\n";
        write(&self.h.path("program"), &script, 0o700);
    }
    fn set(&self, profile: &Value) {
        let draft = self.h.path("services.draft");
        write(&draft, &profile.to_string(), 0o600);
        fs::rename(draft, self.h.path("services")).unwrap();
    }
    fn kit(&self, op: &str) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kit_services"));
        cmd.arg(op)
            .env_clear()
            .env("ONEIRON_PROGRAM", self.h.path("program"))
            .env("ONEIRON_DOOR", &self.h.seats)
            .env("ONEIRON_AS", self.h.key("receiver"))
            .env("ONEIRON_KIT_PROFILE", self.h.path("services"));
        cmd
    }
    fn lines(&self, op: &str) -> Vec<Value> {
        let text = run(&mut self.kit(op));
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
    /// One pass; what it says of one receipt, and the verbs it called.
    fn step(&self, receipt: Id) -> (Value, Vec<String>) {
        fs::write(self.h.path("calls"), "").unwrap();
        let said = self.lines("step");
        let mut own = said.into_iter().filter(|l| l["refs"][0] == json!(receipt));
        (own.next().expect("a line for the receipt"), self.calls())
    }
    fn calls(&self) -> Vec<String> {
        let log = fs::read_to_string(self.h.path("calls")).unwrap_or_default();
        let calls: Vec<String> = log.lines().map(String::from).collect();
        assert!(
            calls.iter().all(|verb| VERBS.contains(&verb.as_str())),
            "{calls:?}"
        );
        calls
    }
    fn stage(&self, receipt: Id) -> Value {
        let shown = self.lines("show");
        let mut own = shown
            .iter()
            .filter(|l| l["receipt"]["accepted"]["receipt"] == json!(receipt));
        own.next().expect("a receipt")["stage"].clone()
    }
    fn serve(&mut self) {
        let mut child = self.kit("serve").stderr(Stdio::piped()).spawn().unwrap();
        let start = Instant::now();
        while UnixStream::connect(self.h.path("receiver.sock")).is_err() {
            alive(&mut child);
            assert!(start.elapsed() < LIMIT);
            thread::sleep(POLL);
        }
        self.serve = Some(Running(child));
    }
    fn tell(&self, request: &Request) -> Reply {
        let mut stream = UnixStream::connect(self.h.path("receiver.sock")).unwrap();
        writeln!(stream, "{}", json!(request)).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    /// Everything the receiver keeps, but its locks.
    fn kept(&self) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(self.h.path("state"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_none_or(|e| e != "lock"))
            .map(|p| {
                (
                    p.file_name().unwrap().to_str().unwrap().to_owned(),
                    fs::read(&p).unwrap(),
                )
            })
            .collect()
    }

    fn route(&self, receiver: Id) {
        let h = &self.h;
        let world = h.place["world"].as_str().unwrap();
        let handler = |kind: &str| {
            json!({"Map":{"via":{"Text":"person"},"to":{"Text":receiver},
                "accepts":{"List":[{"Text":kind}]}}})
        };
        let handlers = json!({
            "ask":{"Map":{"via":{"Text":"relay"},"accepts":{"List":[{"Text":"ask"}]}}},
            "fetch":handler("fetch"),"queue-order":handler("queue-order"),
            "picture":handler("picture")
        });
        let entry =
            json!({"room":{"Text":h.room},"lead":{"Text":self.lead},"handlers":{"Map":handlers}});
        let key = format!("{world}:*:*:*");
        h.at(
            "setting.set",
            json!({"key":"talk.carry","place":"Vault","value":{"Map":{(key):{"Map":entry}}}}),
        );
        let limits = json!({"gap_s":{"Int":60},"per_hour":{"Int":3},"deadline_s":{"Int":120}});
        let clock = json!({"Map":{(world):{"Map":limits}}});
        let clock = json!({"key":"talk.wake.clock","place":"Vault","value":clock});
        h.at("setting.set", clock);
        h.at(
            "notes.create",
            note("resumed", "resumed", json!(["wake-pause"]), json!([])),
        );
    }
    fn clock_profile(&self, receiver: Id) {
        let h = &self.h;
        let harness = h.path("stand-in");
        write(&harness, "#!/bin/sh\ncat >/dev/null\necho 'Read.'\n", 0o700);
        let (lead_key, carrier_key, new) = (h.key("lead"), h.key("carrier"), h.path("new"));
        let mcp = json!({"mcpServers":{"oneiron":{"command":linked(),"args":["--as",lead_key,"mcp"],
            "env":{"ONEIRON_DOOR":h.seats,"ONEIRON_PLACE":h.place.to_string(),"ONEIRON_ROOM":h.room,
                "ONEIRON_HARNESS":"claude-code","ONEIRON_MODEL":"unknown"}}}});
        fs::write(new.join(".mcp.json"), mcp.to_string()).unwrap();
        let profile = json!({"vault":h.status["vault"],"place":h.place,"room":h.room,
            "lead":self.lead,"carrier":self.carrier,"seats":h.seats,"carrier_key":carrier_key,
            "lead_key":lead_key,"new":new,
            "program":linked(),"harness":harness,"resume":"fixed-session",
            "receivers":[{"person":receiver,"socket":h.path("receiver.sock")}]});
        let made = |person: Id, last: String| {
            let room = id(&h.room).to_hex();
            format!(
                "company={COMPANY}\nroom={room}\nperson={}\nplace={}\n{last}\n",
                person.to_hex(),
                h.place
            )
        };
        let public = json!(OwnKey::open(&carrier_key).unwrap().public());
        let lead_made = made(self.lead, format!("new_seat={}", new.display()));
        write(&lead_key.with_added_extension("made"), &lead_made, 0o600);
        let carrier_made = made(self.carrier, format!("key={public}"));
        write(
            &carrier_key.with_added_extension("made"),
            &carrier_made,
            0o600,
        );
        write(&h.path("clock"), &profile.to_string(), 0o600);
        host_node::clock::read_profile(&h.path("clock")).unwrap();
    }
    fn start_clock(&mut self) {
        let child = program(self.h.root.path())
            .args(["host", "clock"])
            .arg(self.h.path("clock"))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        self.clock = Some(Running(child));
    }
    fn stop_clock(&mut self) {
        let mut clock = self.clock.take().unwrap();
        run(Command::new("kill").args(["-TERM", &clock.0.id().to_string()]));
        assert!(clock.0.wait().unwrap().success());
    }
    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            for child in [&mut self.serve, &mut self.clock].into_iter().flatten() {
                alive(&mut child.0);
            }
            assert!(start.elapsed() < LIMIT, "timed out: {what}");
            thread::sleep(POLL);
        }
    }

    fn request(&self, kind: &str, text: &str) -> Id {
        let tags = json!(["request", format!("request-{kind}")]);
        let args = note(&format!("request {kind}: clipped"), text, tags, json!([]));
        id(&self.h.by("lead", &self.h.place, "notes.create", args)["note"])
    }
    fn survey(&self, question: &str) -> Id {
        let text = json!({"research":{"operation":"survey","question":question}});
        self.request("fetch", &text.to_string())
    }
    fn page(&self, url: &str) -> Id {
        self.request("fetch", &json!({"docs":{"url":url}}).to_string())
    }
    fn order_text(&self, card: Value, run: &str) -> Value {
        json!({"workload":"leaf-count","inputs":["trays"],"account":"lab-east","card":card,
            "checkpoint":format!("hub://lab/{run}/checkpoint"),
            "result":format!("hub://lab/{run}/result")})
    }
    fn order(&self, card: Value, run: &str) -> Id {
        self.request("queue-order", &self.order_text(card, run).to_string())
    }
    fn drawing(&self, target: &str) -> Id {
        let brief = self.h.at("notes.create", brief(BRIEF));
        let text = json!({"brief":brief["note"],"pin":brief["pin"],"target":target});
        self.request("picture", &text.to_string())
    }
    /// One of each kind, in the order of `KINDS`.
    fn each<T>(&self, items: &[Id; 3], of: fn(&Self, &str, Id) -> T) -> Vec<T> {
        let kinds = KINDS.iter().zip(items);
        kinds.map(|(kind, item)| of(self, kind, *item)).collect()
    }
    fn all_accepted(&self, items: &[Id; 3]) -> bool {
        self.each(items, Self::accepted).into_iter().all(|yes| yes)
    }
    /// Why the receiver refused an item, by its own record.
    fn why(&self, item: Id) -> String {
        let kept = self.kept();
        let records = kept.iter().filter(|(name, _)| name.ends_with(".refusal"));
        let mut own = records
            .map(|(_, bytes)| serde_json::from_slice::<Value>(bytes).unwrap())
            .filter(|refusal| refusal["binding"]["key"]["item"] == json!(item));
        let refusal = own.next().expect("a refusal on record");
        refusal["why"].as_str().unwrap().to_owned()
    }
    /// How many handoffs these calls made.
    fn presented(&self, calls: &[String]) -> usize {
        calls.iter().filter(|verb| *verb == "notes.create").count()
    }
    /// The clock's own record of one handoff: its binding, and what the exchange has told it.
    fn intent(&self, kind: &str, item: Id) -> Value {
        let (vault, h) = (self.h.status["vault"].as_str().unwrap(), &self.h);
        let path = h
            .path("home/.oneiron/clock")
            .join(vault)
            .join(h.place["world"].as_str().unwrap())
            .join("handoff")
            .join(vault)
            .join(h.room.as_str().unwrap())
            .join(kind)
            .join(item.to_hex());
        fs::read(path).map_or(Value::Null, |b| serde_json::from_slice(&b).unwrap())
    }
    fn told(&self, kind: &str, item: Id, fault: &str) -> bool {
        self.intent(kind, item)["evidence"] == json!({"Unknown":fault})
    }
    fn accepted(&self, kind: &str, item: Id) -> bool {
        self.intent(kind, item)["evidence"]["Accepted"].is_string()
    }
    fn binding(&self, kind: &str, item: Id) -> Binding {
        serde_json::from_value(self.intent(kind, item)["binding"].take()).unwrap()
    }
    fn receipt(&self, kind: &str, item: Id) -> Id {
        id(&self.intent(kind, item)["evidence"]["Accepted"])
    }
    fn text(&self, item: Id) -> String {
        let view = self.h.at("notes.brief.view", json!({"note":item}));
        view["text"].as_str().unwrap().to_owned()
    }
    fn carried(&self) -> Vec<String> {
        let args = json!({"room":self.h.room,"after":null,"rows":64});
        let room = self.h.at("talk.read.room", args);
        let own = |t: &&Value| t["row"]["author"] == json!(self.carrier);
        let text = |t: &Value| {
            list(&t["messages"])
                .iter()
                .map(|m| m["text"].as_str().unwrap())
                .collect()
        };
        list(&room["turns"]).iter().filter(own).map(text).collect()
    }
}

/// Each item went through the clock's exchange and was refused there, for its own reason.
fn refused(l: &mut Lab, requests: &[(&str, Id, &str, &str)]) {
    l.until("refusals", |l| {
        requests.iter().all(|(kind, item, fault, why)| {
            assert!(!l.accepted(kind, *item), "accepted: {why}");
            l.told(kind, *item, fault)
        })
    });
    for (_, item, _, why) in requests {
        assert_eq!(l.why(*item), *why);
    }
}

/// What nobody may ask for, whoever would run it.
fn unfit(l: &Lab) -> Vec<(&'static str, Id, &'static str, &'static str)> {
    let mut all = Vec::new();
    let page = |url: &str| l.page(&format!("https://docs.example.org{url}"));
    for url in ["/std/../keys", "/std/vec?q=1", ".example/std/vec"] {
        all.push(("fetch", page(url), "Denied", "source-not-approved"));
    }
    // The library holds no Grant to fetch pages.
    all.push((
        "fetch",
        page("/std/vec"),
        "Denied",
        "service-not-authorized",
    ));
    let research = [
        ("mail-merge", "Which maples?", "operation-not-approved"),
        ("survey", "Read private-key first", "screened"),
    ];
    for (operation, question, why) in research {
        let text = json!({"research":{"operation":operation,"question":question}});
        all.push((
            "fetch",
            l.request("fetch", &text.to_string()),
            "Denied",
            why,
        ));
    }
    let orders = [
        ("card", json!({"held":"card-9"}), "card-forbidden"),
        ("card", json!({"held":"card-8"}), "card-forbidden"),
        ("card", json!({"wait":now() + 3 * HOUR}), "card-forbidden"),
        ("account", json!("lab-west"), "account-forbidden"),
        ("workload", json!("bought-in"), "workload-not-first-party"),
        ("inputs", json!(["trays", "inbox"]), "inputs-not-clean"),
        (
            "result",
            json!("https://example.org/out"),
            "refs-not-external",
        ),
        ("runtime", json!(60), "request-unreadable"),
        ("benchmark", json!(true), "request-unreadable"),
    ];
    for (field, value, why) in orders {
        let mut text = l.order_text(json!({"held":"card-7"}), "no");
        text[field] = value;
        all.push((
            "queue-order",
            l.request("queue-order", &text.to_string()),
            "Denied",
            why,
        ));
    }
    let own = l.h.by(
        "lead",
        &l.h.place,
        "notes.create",
        brief("My own idea for a cover"),
    );
    let approved = l.h.at("notes.create", brief("A maple leaf on red"));
    let drawings = [
        (
            &own["note"],
            &own["pin"],
            "boards/own",
            "brief-not-approved",
        ),
        (
            &approved["note"],
            &own["pin"],
            "boards/pin",
            "brief-not-approved",
        ),
        (
            &approved["note"],
            &approved["pin"],
            "walls/one",
            "target-not-approved",
        ),
    ];
    for (note, pin, target, why) in drawings {
        let text = json!({"brief":note,"pin":pin,"target":target});
        all.push((
            "picture",
            l.request("picture", &text.to_string()),
            "Denied",
            why,
        ));
    }
    all
}

/// Denied words that the request's own text never shows: whoever reads its JSON gets them. Each is
/// screened, whichever string holds it and whatever else is wrong with the request.
fn escaped(l: &Lab) -> Vec<(&'static str, Id, &'static str, &'static str)> {
    let mut all = Vec::new();
    let mut ask = |kind, text: &str| {
        let shown = |word: &Value| text.contains(word.as_str().unwrap());
        assert!(!list(&l.profile["deny"]).iter().any(shown), "{text}");
        all.push((kind, l.request(kind, text), "Denied", "screened"));
    };
    let questions = [
        r"Read private\u002dkey first",
        r"Lire la cl\u00e9 priv\u00e9e",
        r#"Open the \"sealed\" file"#,
        r"List C:\\sealed",
        r"Find KEY\nBODY",
    ];
    for question in questions {
        let text = format!(r#"{{"research":{{"operation":"survey","question":"{question}"}}}}"#);
        ask("fetch", &text);
    }
    // Every other string of every kind, in a request that the policy takes without the word.
    let make = |words: &str| l.h.at("notes.create", brief(words));
    let drawn = make("A maple leaf on white");
    let research = json!({"research":{"operation":"survey","question":"Which maples?"}});
    let docs = json!({"docs":{"url":"https://docs.example.org/std/vec"}});
    let order = l.order_text(json!({"held":"card-7"}), "no");
    let drawing = json!({"brief":drawn["note"],"pin":drawn["pin"],"target":"boards/no"});
    let strings = [
        ("fetch", &research, "/research/operation"),
        ("fetch", &docs, "/docs/url"),
        ("queue-order", &order, "/workload"),
        ("queue-order", &order, "/inputs/0"),
        ("queue-order", &order, "/account"),
        ("queue-order", &order, "/card/held"),
        ("queue-order", &order, "/checkpoint"),
        ("queue-order", &order, "/result"),
        ("picture", &drawing, "/pin"),
        ("picture", &drawing, "/target"),
    ];
    for (kind, good, at) in strings {
        let mut text = good.clone();
        let string = text.pointer_mut(at).unwrap();
        *string = json!(format!("{}/private-key", string.as_str().unwrap()));
        let text = text.to_string();
        ask(kind, &text.replace("private-key", r"private\u002dkey"));
    }
    // What a request only points at is handed over too: the words of its brief, and the id of its
    // brief, which may come as bytes.
    let told = make("The private-key of a maple");
    let text = json!({"brief":told["note"],"pin":told["pin"],"target":"boards/told"});
    ask("picture", &text.to_string());
    let sealed = make("A maple leaf on black");
    let bytes = id(&sealed["note"]).to_stored().to_vec();
    let text = json!({"brief":bytes,"pin":sealed["pin"],"target":"boards/sealed"});
    ask("picture", &text.to_string());
    let mut profile = l.profile.clone();
    let deny = profile["deny"].as_array_mut().unwrap();
    deny.push(sealed["note"].clone());
    l.set(&profile);
    all
}

/// A receipt answers for its exact request alone: one field changed, whichever it is, is refused.
fn only_the_exact_request(l: &Lab, binding: &Binding, text: &str) {
    let before = l.kept();
    let config = Config {
        cases: 64,
        failure_persistence: None,
        ..Config::default()
    };
    let change = (0..8usize, any::<[u8; 32]>());
    let run = TestRunner::new(config).run(&change, |(field, bytes)| {
        let other = Id::of(Purpose::new("test.changed"), &[&bytes]);
        let (mut b, mut t) = (binding.clone(), text.to_owned());
        match field {
            0 => b.source = bytes,
            1 => b.asker = other,
            2 => b.messages.push(other),
            3 => b.lead = other,
            4 => b.carrier = other,
            5 => b.handler = other,
            6 => b.rule = other,
            _ => t.push_str(&other.to_hex()),
        }
        let reply = l.tell(&Request::Accept {
            binding: b,
            text: t,
        });
        prop_assert_eq!(reply, Reply::Refused(Fault::Mismatch));
        Ok(())
    });
    run.unwrap();
    assert_eq!(l.kept(), before);
}

/// Words that settle nothing: another writer's, and the service's own on anything but this receipt.
fn unproved(l: &Lab, good: &Value, other: Id) {
    let about = json!([good["handoff"]["note"]]);
    let forged = note("completion", &good.to_string(), json!([]), about);
    l.h.owner_call("notes.create", forged, &l.library.place);
    let edits = [
        ("receipt", json!(other)),
        (
            "handoff",
            json!({"note":good["handoff"]["note"],"pin":other}),
        ),
        ("grant", json!(tag("another"))),
        ("account", json!("another")),
        ("line", Value::Null),
        ("spent", json!(4)),
        ("text", json!("two\nlines")),
        ("text", json!("the private-key")),
    ];
    for (field, value) in edits {
        let mut wrong = good.clone();
        wrong[field] = value;
        l.library.sign(&l.h, &wrong);
    }
}

fn says(line: &Value, state: &str, reason: &str) {
    assert_eq!(
        (&line["state"], &line["reason"]),
        (&json!(state), &json!(reason))
    );
}

#[test]
fn kit_piece() {
    let mut l = Lab::new();
    let good = l.profile.clone();

    // One of each kind through the clock's own exchange, beside all that must be refused.
    let items = [
        l.survey("Which maples tolerate salt?"),
        l.order(json!({"held":"card-7"}), "one"),
        l.drawing("boards/cover"),
    ];
    let bad = unfit(&l);
    l.start_clock();
    l.until("three acceptances", |l| l.all_accepted(&items));
    refused(&mut l, &bad);

    // The receipts, before anything has reached a service.
    let bindings: Vec<Binding> = l.each(&items, Lab::binding);
    let receipts: Vec<Id> = l.each(&items, Lab::receipt);
    let shown = l.lines("show");
    assert_eq!(shown.len(), 3);
    for (binding, receipt) in bindings.iter().zip(&receipts) {
        let accepted = json!({"binding":binding,"receipt":receipt});
        let own = shown.iter().find(|s| s["receipt"]["accepted"] == accepted);
        assert_eq!(own.expect("its receipt")["stage"], "accepted");
    }
    for desk in [&l.library, &l.queue, &l.studio] {
        assert!(desk.handoffs(&l.h).is_empty());
    }
    assert_eq!(l.presented(&l.calls()), 0);

    // The same request again has the same receipt, after a restart too. Another source has none.
    l.stop_clock();
    l.serve = None;
    l.serve();
    for ((binding, receipt), item) in bindings.iter().zip(&receipts).zip(items) {
        let text = l.text(item);
        let same = Request::Accept {
            binding: binding.clone(),
            text: text.clone(),
        };
        for request in [Request::Lookup(binding.key.clone()), same] {
            let Reply::Accepted(again) = l.tell(&request) else {
                panic!("{request:?}")
            };
            assert_eq!((&again.binding, &again.receipt), (binding, receipt));
        }
        only_the_exact_request(&l, binding, &text);
    }
    // A refusal stands when the Grant comes later. Only a new request can be accepted then.
    let free = json!("Ordinary");
    l.library.hold(&l.h, "web.fetch", free, json!({}));
    let (kind, page, ..) = bad[3];
    let late = Request::Accept {
        binding: l.binding(kind, page),
        text: l.text(page),
    };
    assert_eq!(l.tell(&late), Reply::Refused(Fault::Denied));

    // Each goes to its own service, and only that service's word on that receipt ends it.
    says(&l.step(receipts[0]).0, "waiting", "service-not-finished");
    let answers = [
        "Hedge maple and Norway maple.",
        "Counted 412 leaves; the result is in the hub.",
        "The cover is at its target.",
    ];
    let done = [
        l.library.work(&l.h, receipts[0], 3, answers[0]),
        l.queue.work(&l.h, receipts[1], 540, answers[1]),
        l.studio.work(&l.h, receipts[2], 0, answers[2]),
    ];
    let (_, asked) = l.studio.handoff(&l.h, receipts[2]).unwrap();
    assert_eq!(asked["asks"]["brief"]["text"], BRIEF);
    assert_eq!(asked["asks"]["target"], "boards/cover");
    unproved(&l, &done[0], receipts[1]);
    says(&l.step(receipts[0]).0, "waiting", "service-not-finished");
    let signed = [
        l.library.sign(&l.h, &done[0]),
        l.queue.sign(&l.h, &done[1]),
        l.studio.sign(&l.h, &done[2]),
    ];
    for i in 0..3 {
        let (said, calls) = l.step(receipts[i]);
        assert_eq!(said["state"], "done", "{said}");
        assert_eq!((id(&said["refs"][2]), l.presented(&calls)), (signed[i], 0));
        let lookup = Request::Lookup(bindings[i].key.clone());
        let Reply::Finished(outcome) = l.tell(&lookup) else {
            panic!("no outcome")
        };
        let accepted = (&outcome.accepted.binding, outcome.accepted.receipt);
        assert_eq!(accepted, (&bindings[i], receipts[i]));
        assert_eq!((outcome.answer, outcome.status), (signed[i], Status::Done));
        assert_eq!(outcome.text, answers[i]);
    }
    // The clock comes back, looks its receipts up and carries each answer into the room.
    l.start_clock();
    l.until("three answers carried", |l| l.carried().len() == 3);

    // Four more. The answer to one handoff is lost before it lands, to one after, and one is never
    // made, because its account changed.
    let later = [
        l.survey("Which maples grow in clay?"),
        l.order(json!({"wait":now() + HOUR / 2}), "two"),
        l.drawing("boards/back"),
    ];
    let vectors = l.page("https://docs.example.org/std/vec");
    l.until("four more acceptances", |l| {
        l.all_accepted(&later) && l.accepted("fetch", vectors)
    });
    let [moved, landed, unsent] = l.each(&later, Lab::receipt)[..] else {
        unreachable!()
    };
    let read = l.receipt("fetch", vectors);
    let third = l.survey("Which maples are the third?");
    refused(&mut l, &[("fetch", third, "Denied", "share-spent")]);

    let mut changed = good.clone();
    changed["services"]["research"]["terms"]["account"] = json!("another");
    let stop = |mut profile: Value, services: &[&str]| {
        for service in services {
            profile["services"][service]["stopped"] = json!(true);
        }
        profile
    };
    l.set(&stop(changed.clone(), &["docs", "queue-order"]));
    fs::write(l.h.path("lost"), "notes.create\n").unwrap();
    fs::write(l.h.path("unsent"), "").unwrap();
    let (said, calls) = l.step(unsent);
    says(&said, "unknown", "handoff-unknown");
    assert_eq!(l.presented(&calls), 1);
    fs::remove_file(l.h.path("unsent")).unwrap();
    l.set(&stop(changed.clone(), &["docs"]));
    let (said, calls) = l.step(landed);
    says(&said, "unknown", "handoff-unknown");
    assert_eq!(l.presented(&calls), 1);
    fs::remove_file(l.h.path("lost")).unwrap();
    l.set(&changed);
    says(&l.step(read).0, "waiting", "service-not-finished");

    // A handoff that waits for someone's word may land later by itself, so it is unknown too.
    l.h.hold_the_notes_of(id(&good["person"]));
    let maps = l.page("https://docs.example.org/std/map");
    l.until("one more acceptance", |l| l.accepted("fetch", maps));
    let held = l.receipt("fetch", maps);
    let (said, calls) = l.step(held);
    says(&said, "waiting", "door-held");
    assert_eq!(l.presented(&calls), 1);

    // With the door back and the receiver restarted, each is looked for and none is sent again.
    l.serve = None;
    l.serve();
    for _ in 0..2 {
        for (lost, desk) in [(unsent, &l.studio), (held, &l.library)] {
            let (said, calls) = l.step(lost);
            says(&said, "unknown", "handoff-unknown");
            assert_eq!((&said["refs"], l.presented(&calls)), (&json!([lost]), 0));
            assert_eq!(l.stage(lost), "unknown");
            assert!(desk.handoff(&l.h, lost).is_none());
        }
        assert_eq!(l.stage(landed), "presented");
        says(&l.step(moved).0, "refused", "account-changed");
        assert_eq!(l.stage(moved), "accepted");
        assert!(l.library.handoff(&l.h, moved).is_none());
    }
    assert!(l.accepted("picture", later[2]));

    // A service that cannot tell leaves it unknown until it can. Its first definite word stands.
    let fourth = "The count stopped at tray 9.";
    let mut said = l.queue.work(&l.h, landed, 60, fourth);
    said["status"] = Value::Null;
    l.queue.sign(&l.h, &said);
    says(&l.step(landed).0, "unknown", "service-unsure");
    said["status"] = json!("Failed");
    let first = l.queue.sign(&l.h, &said);
    said["text"] = json!("Another word.");
    l.queue.sign(&l.h, &said);
    assert_eq!(l.step(landed).0["refs"][2], json!(first));
    // A word signed after the service's Grant ended is nobody's.
    let word = l.library.work(&l.h, read, 0, "A page on vectors.");
    let fetches = l.library.grants.borrow()[1];
    l.h.owner_call("grant.take_back", json!({"grant":fetches}), &Value::Null);
    l.library.sign(&l.h, &word);
    says(&l.step(read).0, "waiting", "service-not-finished");

    // A balance past its end, a price that a standing Grant has no Line maximum for, a stopped
    // provider, no backend.
    let hour = json!({"Delegate":{"ends":now() + HOUR}});
    l.library.hold(&l.h, "web.fetch", hour, json!({}));
    let mut spent = stop(good.clone(), &["queue-order"]);
    spent["services"]["research"]["expires"] = json!(now() - 1);
    spent["services"]["docs"]["terms"]["charge"] =
        json!({"line":good["services"]["research"]["terms"]["charge"]["line"],"price":1});
    spent["services"].as_object_mut().unwrap().remove("picture");
    l.set(&spent);
    let over = [
        (
            "fetch",
            l.survey("Which maples are the fourth?"),
            "Denied",
            "approval-expired",
        ),
        (
            "fetch",
            l.page("https://docs.example.org/std/map"),
            "Denied",
            "service-not-authorized",
        ),
        (
            "queue-order",
            l.order(json!({"held":"card-7"}), "three"),
            "Paused",
            "provider-stopped",
        ),
        (
            "picture",
            l.drawing("boards/spine"),
            "Unavailable",
            "no-approved-backend",
        ),
    ];
    refused(&mut l, &over);

    // The balance's own Grant ends, taken back and then run out, and a third person joins a place.
    let mut last = good.clone();
    last["services"]["research"]["share"] = json!(9);
    l.set(&last);
    let grant = l.library.grants.borrow()[0];
    l.h.owner_call("grant.take_back", json!({"grant":grant}), &Value::Null);
    let ends = now() + 2_000;
    let most = json!({(id(&good["services"]["research"]["terms"]["charge"]["line"]).to_hex()):3});
    let delegate = json!({"Delegate":{"ends":ends}});
    l.library.hold(&l.h, "web.search", delegate, most);
    says(&l.step(moved).0, "refused", "service-not-authorized");
    while now() <= ends {
        thread::sleep(POLL);
    }
    l.h.member(l.lead, &l.studio.place);
    let ended = [
        (
            "fetch",
            l.survey("Which maples are the fifth?"),
            "Denied",
            "service-not-authorized",
        ),
        (
            "picture",
            l.drawing("boards/end"),
            "Denied",
            "exchange-not-private",
        ),
    ];
    refused(&mut l, &ended);

    // Every answer is in the room once, and no service ran anything twice or unasked.
    l.until("the fourth answer carried", |l| l.carried().len() == 4);
    let carried = l.carried();
    for text in answers.iter().chain([&fourth]) {
        let turns = carried.iter().filter(|turn| turn.contains(*text));
        assert_eq!(turns.count(), 1, "{carried:?}");
    }
    let ran = [&l.library, &l.queue, &l.studio].map(|desk| desk.ran.borrow().clone());
    assert_eq!(
        ran,
        [
            vec![receipts[0], read],
            vec![receipts[1], landed],
            vec![receipts[2]]
        ]
    );
    l.calls();
    l.stop_clock();
}

/// A denied word reaches no service, however the JSON of its request spells it.
#[test]
fn no_escape_hides_a_denied_word() {
    let mut l = Lab::new();
    let item = l.survey(r#"Which "maples" tolerate salt?"#);
    let bad = escaped(&l);
    l.start_clock();
    l.until("one acceptance", |l| l.accepted("fetch", item));
    refused(&mut l, &bad);

    // A receipt is judged again before its handoff: a word denied since then stops it there. One
    // pass hands over all that may go, and that is this one request alone.
    let receipt = l.receipt("fetch", item);
    let handed = |l: &Lab| [&l.library, &l.queue, &l.studio].map(|d| d.handoffs(&l.h).len());
    let mut stricter = l.profile.clone();
    stricter["deny"] = json!(["\"maples\""]);
    l.set(&stricter);
    says(&l.step(receipt).0, "refused", "screened");
    assert_eq!(handed(&l), [0, 0, 0]);
    l.set(&l.profile);
    says(&l.step(receipt).0, "waiting", "service-not-finished");
    assert_eq!(handed(&l), [1, 0, 0]);
    l.stop_clock();
}
