//! The bus through the linked program: each scope a place of its own in a real vault, the broker's
//! own key, a program that logs every call it is asked, and one release asked on the control
//! descriptor before each write and before each served read.
use core_pack_api::base::fingerprint::{Id, Purpose};
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DENIED: &str = "private-key";
const PREFIX: &str = "CUSTODY:";
const ASK: &str = "Count seedlings in tray 2";

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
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
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success());
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        let installed = output_of(
            Command::new(&home.program)
                .args(["install", "notes"])
                .env(door::DOOR_VAR, &owner),
        );
        assert!(installed.status.success(), "{installed:?}");
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        self.at(&self.place, verb, args)
    }

    fn at(&self, place: &Value, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({"verb":verb, "args":args, "place":place,
            "call":format!("{verb} {:?}", Instant::now())});
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.owner(
                "checkin.answer",
                json!({"ask":ask["ask"], "effect":ask["effect"],
                "reply":"ApproveOnce", "proof":"ConfirmByHand"}),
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

    fn enrol(&self, label: &str) -> Seat {
        let invite = self.owner(
            "people.invite",
            json!({"kind":"Agent", "label":label,
            "lasts":86_400_000, "by_link":false, "asks_account":false}),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        self.owner(
            "machine.name_agent",
            json!({"agent":id, "machine":self.status["machine"],
            "moved_from":null}),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        Seat { id, folder }
    }

    /// A place of its own for one scope, with a room in it, and its members' grants there.
    fn scope(&self, name: &str, members: &[&Seat]) -> Value {
        let mut place = self.place.clone();
        let id = Id::of(Purpose::new("test.bus"), &[name.as_bytes()]);
        place["relationship"] = json!({"One":id});
        let room = self.at(&place, "scope.make_room", Value::Null);
        for seat in members {
            self.owner(
                "grant.give_role",
                json!({"holder":{"kind":"Person", "id":seat.id},
                "role":"member", "reach":{"At":place}}),
            );
            self.at(
                &place,
                "scope.add_to_room",
                json!({"room":room, "who":seat.id,
                "history":"Full", "role":null}),
            );
        }
        json!({"place":place, "room":room})
    }

    /// An observation note written by `seat` at the scope's place, titled and tagged `tag`.
    fn note(&self, seat: &Seat, scope: &Value, tag: &str, body: &Value) -> Value {
        let args = json!({"kind":"observation", "title":tag, "tags":[tag], "about":[],
            "text":body.to_string(), "overrides":{}, "source":"Generated",
            "written_from":[], "origin":null});
        let params = json!({"verb":"notes.create", "place":scope["place"], "args":args});
        let key = OwnKey::open(&seat.folder).unwrap();
        let (mut reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].take()
    }
}

/// The linked program behind a script that logs each call. While `lose` holds a pattern, a call
/// that matches it runs and lands, and its answer is lost.
fn write_wrapper(script: &Path, log: &Path, lose: &Path, real: &Path) {
    let (log, lose, real) = (log.display(), lose.display(), real.display());
    let lines = [
        "#!/bin/sh".to_string(),
        format!("printf 'call %s\\n' \"$*\" >> '{log}'"),
        format!("if [ -s '{lose}' ]; then"),
        format!("  read -r lose < '{lose}'"),
        "  case \"$*\" in".to_string(),
        format!("    $lose) '{real}' \"$@\" > /dev/null 2>&1; exit 1 ;;"),
        "  esac".to_string(),
        "fi".to_string(),
        format!("exec '{real}' \"$@\""),
    ];
    std::fs::write(script, lines.join("\n") + "\n").unwrap();
    std::fs::set_permissions(script, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// What one run of the piece left: its reply, the releases it asked for, and its calls and
/// releases in the order they came.
struct Run {
    reply: Value,
    gos: usize,
    calls: Vec<String>,
}

struct Bus {
    home: Home,
    broker: Seat,
    lead: Seat,
    helper: Seat,
    other: Seat,
    stranger: Seat,
    profile: Value,
    program: PathBuf,
    log: PathBuf,
    lose: PathBuf,
}

impl Bus {
    fn start() -> Self {
        let home = Home::start();
        let broker = home.enrol("broker");
        let lead = home.enrol("lead");
        let helper = home.enrol("helper");
        let other = home.enrol("other");
        let stranger = home.enrol("stranger");
        let mut profile = json!({"broker":broker.id, "seat":broker.id, "revision":"profile-1",
            "journal":home.scope("journal", &[&broker]), "roster":{},
            "deny":[DENIED], "line_prefix":[PREFIX]});
        let people = [
            (&lead, "lead", json!([helper.id])),
            (&helper, "assistant", json!([])),
            (&other, "lead", json!([stranger.id])),
            (&stranger, "assistant", json!([])),
        ];
        for (seat, role, assistants) in people {
            let label = seat.folder.file_name().unwrap().to_str().unwrap();
            let members = [&broker, seat];
            profile["roster"][seat.id.as_str().unwrap()] = json!({"role":role,
                "assistants":assistants,
                "inbox":home.scope(&format!("{label}-in"), &members),
                "delivery":home.scope(&format!("{label}-out"), &members)});
        }
        let folder = home.machine.folder();
        let program = folder.join("program.sh");
        let log = folder.join("calls.log");
        let lose = folder.join("lose");
        write_wrapper(&program, &log, &lose, &home.program);
        Self {
            home,
            broker,
            lead,
            helper,
            other,
            stranger,
            profile,
            program,
            log,
            lose,
        }
    }

    fn scope_of(&self, seat: &Seat, key: &str) -> &Value {
        &self.profile["roster"][seat.id.as_str().unwrap()][key]
    }

    fn frame(&self, seat: &Seat, scope: &Value, note: &Value, phase: &str, input: Value) -> Value {
        json!({"vault":self.home.status["vault"], "place":scope["place"], "room":scope["room"],
            "lead":seat.id, "source":note["note"], "revision":note["pin"], "phase":phase,
            "settings":{"bus":{"title_chars":20, "task_chars":10, "message_chars":8,
                "cancel_chars":6, "parts":3, "writes_per_minute":1000, "tasks_per_day":1000,
                "messages_per_day":1000, "pending_per_receiver":1000}},
            "input":input})
    }

    /// A request as its sender hands it in: a bus-in note in their own inbox, and its frame.
    fn request(&self, seat: &Seat, input: &Value) -> Value {
        let scope = self.scope_of(seat, "inbox");
        let note = self.home.note(seat, scope, "bus-in", input);
        self.frame(seat, scope, &note, "request", input.clone())
    }

    /// A reader's frame for `new`, its source one delivery note in their own delivery scope,
    /// and the profile of a launch at the reader's own seat.
    fn read(&self, seat: &Seat, note: &Value) -> (Value, Value) {
        let scope = self.scope_of(seat, "delivery");
        let view = self
            .home
            .at(&scope["place"], "notes.brief.view", json!({"note":note}));
        let source = json!({"note":note, "pin":view["note"]["pin"]});
        let mut profile = self.profile.clone();
        profile["seat"] = seat.id.clone();
        (self.frame(seat, scope, &source, "read", json!({})), profile)
    }

    /// A request run at the broker's seat, every release given.
    fn send(&self, frame: &Value) -> Run {
        let op = frame["input"]["kind"].as_str().unwrap();
        self.run(&self.broker, &self.profile, op, frame, &[])
    }

    /// One run of the piece. Each `go` is logged where it came among the calls and answered by
    /// `answers` in turn, then by the frame's revision.
    fn run(&self, seat: &Seat, profile: &Value, op: &str, frame: &Value, answers: &[&str]) -> Run {
        std::fs::write(&self.log, "").unwrap();
        let file = tempfile::NamedTempFile::new_in(self.home.machine.folder()).unwrap();
        serde_json::to_writer(&file, profile).unwrap();
        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o400)).unwrap();
        // The child's control descriptor is fd 2; its stdout is the reply alone.
        let (peer, child) = UnixStream::pair().unwrap();
        let mut command = Command::new("python3");
        command
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "tools/house/kit/bus.py", op])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", &self.home.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_KIT_PROFILE", file.path())
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)));
        let mut process = command.spawn().unwrap();
        // The command keeps the child's end open until it is dropped.
        drop(command);
        serde_json::to_writer(process.stdin.take().unwrap(), frame).unwrap();
        let go = format!("go {}\n", frame["source"].as_str().unwrap());
        let release = frame["revision"].to_string();
        let mut control = BufReader::new(peer);
        let mut gos = 0;
        loop {
            let mut line = String::new();
            if control.read_line(&mut line).unwrap() == 0 {
                break;
            }
            assert_eq!(line, go);
            let mut log = std::fs::OpenOptions::new()
                .append(true)
                .open(&self.log)
                .unwrap();
            writeln!(log, "go").unwrap();
            let answer = answers.get(gos).copied().unwrap_or(release.as_str());
            writeln!(control.get_mut(), "{answer}").unwrap();
            gos += 1;
        }
        let output = process.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        // One JSON object on one line, and nothing else, whatever the state.
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.ends_with('\n') && text.lines().count() == 1, "{text}");
        let reply: Value = serde_json::from_str(&text).unwrap();
        let fields: Vec<_> = reply.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["reason", "refs", "state"]);
        let states = ["done", "refused", "waiting", "unknown"];
        assert!(
            states.contains(&reply["state"].as_str().unwrap()),
            "{reply}"
        );
        assert!(!reply["reason"].as_str().unwrap().is_empty());
        if reply["state"] != "done" {
            assert_eq!(reply["refs"], json!([]));
        }
        let log = std::fs::read_to_string(&self.log).unwrap();
        let calls = log.lines().map(str::to_string).collect();
        Run { reply, gos, calls }
    }

    /// The notes at a scope's place.
    fn count(&self, scope: &Value) -> usize {
        let notes = self
            .home
            .at(&scope["place"], "notes.list", json!({"kind":"observation"}));
        notes.as_array().unwrap().len()
    }

    /// One delivered part as the owner reads it in the reader's delivery scope.
    fn delivered(&self, seat: &Seat, note: &Value) -> Value {
        let place = &self.scope_of(seat, "delivery")["place"];
        let view = self
            .home
            .at(place, "notes.brief.view", json!({"note":note}));
        assert_eq!(view["note"]["kind"], "observation");
        assert_eq!(view["note"]["writer"], self.broker.id);
        assert_eq!(view["note"]["editor"], self.broker.id);
        let mut body: Value = serde_json::from_str(view["text"].as_str().unwrap()).unwrap();
        body["note"] = note.clone();
        body
    }
}

/// A refusal: no refs, and not one note written.
fn refused(run: &Run) {
    assert_eq!(run.reply["state"], "refused", "{}", run.reply);
    let wrote = run.calls.iter().any(|call| call.contains(" notes.create "));
    assert!(!wrote, "{:?}", run.calls);
}

/// The reply quotes none of the words it was given or screened.
fn quiet(run: &Run, input: &Value) {
    let said = format!("{} {}", run.reply["reason"], run.reply["refs"]);
    let text = input["text"].as_str().unwrap_or_default();
    let title = input["title"].as_str().unwrap_or_default();
    for words in [DENIED, PREFIX, text, title] {
        assert!(words.is_empty() || !said.contains(words), "{words}: {said}");
    }
}

/// The notes a run wrote, each just after a release of its own, as their call lines: the place
/// and a call key that is never empty.
fn writes(run: &Run) -> Vec<&str> {
    let mut written = Vec::new();
    for (at, call) in run.calls.iter().enumerate() {
        if call.contains(" notes.create ") {
            assert!(at > 0 && run.calls[at - 1] == "go", "{:?}", run.calls);
            let key = call.split(" --call ").nth(1).unwrap_or_default();
            assert!(!key.is_empty(), "{call}");
            written.push(call.as_str());
        }
    }
    written
}

/// What names the place of a scope alone in a call's line: the id of its relationship.
fn marker(scope: &Value) -> &str {
    scope["place"]["relationship"]["One"].as_str().unwrap()
}

fn task(to: &Seat, id: &str, text: &str) -> Value {
    json!({"id":id, "kind":"delegate", "to":to.id, "title":"Seeds", "text":text,
        "part":1, "parts":1})
}

fn follow(kind: &str, to: &Seat, id: &str, re: &Value, text: &str) -> Value {
    json!({"id":id, "kind":kind, "to":to.id, "re":re, "text":text, "part":1, "parts":1})
}

/// Refusals of every kind come before the first write: nothing lands in the journal or in any
/// delivery scope, and no reply quotes what it screened.
fn refusals(bus: &Bus) {
    let good = task(&bus.helper, "ask", ASK);
    let changes = [
        ("title", json!(format!("a {DENIED}"))),
        // The denied word straddles the cut between parts 1 and 2.
        ("text", json!(format!("abcdef{DENIED}xyz"))),
        ("text", json!(format!("{PREFIX} hold"))),
        ("text", json!(format!("first\n{PREFIX} hold"))),
        ("title", json!("t".repeat(21))),
        ("text", json!("x".repeat(31))),
        ("to", bus.other.id.clone()),
        ("to", bus.stranger.id.clone()),
        ("to", bus.broker.id.clone()),
        ("part", json!(2)),
        ("parts", json!(2)),
        ("thread", json!("chosen")),
        ("re", json!("anything")),
        ("actor", bus.lead.id.clone()),
    ];
    for (key, value) in changes {
        let mut input = good.clone();
        input[key] = value;
        let run = bus.send(&bus.request(&bus.lead, &input));
        refused(&run);
        quiet(&run, &input);
    }
    let frame = bus.request(&bus.lead, &good);
    refused(&bus.run(&bus.broker, &bus.profile, "reply", &frame, &[]));
    let mut frames = Vec::new();
    for (key, value) in [
        ("room", bus.scope_of(&bus.helper, "inbox")["room"].clone()),
        ("place", bus.profile["journal"]["place"].clone()),
        ("phase", json!("read")),
        ("vault", bus.home.status["machine"].clone()),
        ("revision", json!("stale")),
        ("lead", bus.helper.id.clone()),
    ] {
        let mut bad = frame.clone();
        bad[key] = value;
        frames.push(bad);
    }
    let mut edited = frame.clone();
    edited["input"]["text"] = json!("Count seedlings in tray 3");
    frames.push(edited);
    let settings = [
        ("parts", json!("3")),
        ("parts", json!(true)),
        ("tasks_per_day", json!(-1)),
        ("title_chars", json!(1.5)),
    ];
    for (key, value) in settings {
        let mut bad = frame.clone();
        bad["settings"]["bus"][key] = value;
        frames.push(bad);
    }
    let mut missing = frame.clone();
    missing["settings"]["bus"]
        .as_object_mut()
        .unwrap()
        .remove("parts");
    frames.push(missing);
    let inbox = bus.scope_of(&bus.lead, "inbox");
    for (writer, tag) in [(&bus.broker, "bus-in"), (&bus.lead, "bus-delivery")] {
        let note = bus.home.note(writer, inbox, tag, &good);
        frames.push(bus.frame(&bus.lead, inbox, &note, "request", good.clone()));
    }
    for bad in &frames {
        refused(&bus.send(bad));
    }
    let lead = bus.lead.id.as_str().unwrap();
    let helper = bus.helper.id.as_str().unwrap();
    let mut profiles = Vec::new();
    for (pointer, value) in [
        ("/seat".to_string(), bus.lead.id.clone()),
        ("/revision".to_string(), json!(1)),
        ("/deny".to_string(), json!([""])),
        (format!("/roster/{lead}/role"), json!("owner")),
        (
            format!("/roster/{helper}/assistants"),
            json!([bus.stranger.id]),
        ),
    ] {
        let mut profile = bus.profile.clone();
        *profile.pointer_mut(&pointer).unwrap() = value;
        profiles.push(profile);
    }
    let mut listed = bus.profile.clone();
    listed["roster"][bus.broker.id.as_str().unwrap()] = bus.profile["roster"][helper].clone();
    profiles.push(listed);
    for profile in &profiles {
        refused(&bus.run(&bus.broker, profile, "delegate", &frame, &[]));
    }
    // The lead's own key is not the broker's seat.
    refused(&bus.run(&bus.lead, &bus.profile, "delegate", &frame, &[]));
    for answer in ["stop", "null", "\"stale\"", "{"] {
        let run = bus.run(&bus.broker, &bus.profile, "delegate", &frame, &[answer]);
        refused(&run);
        assert_eq!(run.gos, 1);
    }
    assert_eq!(bus.count(&bus.profile["journal"]), 0);
    for seat in [&bus.lead, &bus.helper, &bus.other, &bus.stranger] {
        assert_eq!(bus.count(bus.scope_of(seat, "delivery")), 0);
    }
}

/// A delegation lands as one journal note, then its parts in order, each after a release of its
/// own. A replay of the same frame writes nothing more, with the same call keys.
fn delegated(bus: &Bus) -> Vec<Value> {
    let frame = bus.request(&bus.lead, &task(&bus.helper, "ask", ASK));
    let first = bus.send(&frame);
    assert_eq!(first.reply["state"], "done", "{}", first.reply);
    let written = writes(&first);
    assert_eq!((written.len(), first.gos), (4, 4));
    assert!(written[0].contains(marker(&bus.profile["journal"])));
    let delivery = bus.scope_of(&bus.helper, "delivery");
    assert!(
        written[1..]
            .iter()
            .all(|call| call.contains(marker(delivery)))
    );
    let again = bus.send(&frame);
    assert_eq!(again.reply, first.reply);
    assert_eq!(writes(&again), written);
    assert_eq!(bus.count(&bus.profile["journal"]), 1);
    assert_eq!(bus.count(delivery), 3);
    let refs = first.reply["refs"].as_array().unwrap();
    let parts: Vec<Value> = refs
        .iter()
        .map(|note| bus.delivered(&bus.helper, note))
        .collect();
    let mut text = String::new();
    for (at, body) in parts.iter().enumerate() {
        assert_eq!(
            (&body["actor"], &body["to"]),
            (&bus.lead.id, &bus.helper.id)
        );
        assert_eq!(body["thread"], parts[0]["thread"]);
        assert_eq!((&body["part"], &body["parts"]), (&json!(at + 1), &json!(3)));
        assert!(body["id"].is_string() && body["id"] != "ask", "{body}");
        let words = body["text"].as_str().unwrap();
        assert!(words.chars().count() <= 10);
        text.push_str(words);
    }
    assert_eq!(text, ASK);
    let ids: HashSet<_> = parts.iter().map(|body| body["id"].to_string()).collect();
    assert_eq!(ids.len(), 3);
    parts
}

/// A stop after the journal note leaves the rest waiting; an answer lost after its commit, or an
/// unanswered list in a delivery scope, leaves the outcome unknown. The same frame then finishes
/// what was started, once.
fn interrupted(bus: &Bus) {
    let journal = &bus.profile["journal"];
    let delivery = bus.scope_of(&bus.helper, "delivery");
    let later = bus.request(&bus.lead, &task(&bus.helper, "later", "Water beds"));
    let pin = later["revision"].to_string();
    let run = bus.run(
        &bus.broker,
        &bus.profile,
        "delegate",
        &later,
        &[&pin, "stop"],
    );
    assert_eq!(run.reply["state"], "waiting", "{}", run.reply);
    assert_eq!(writes(&run).len(), 1);
    assert_eq!((bus.count(journal), bus.count(delivery)), (2, 3));
    assert_eq!(bus.send(&later).reply["state"], "done");
    assert_eq!((bus.count(journal), bus.count(delivery)), (2, 4));
    let lost = bus.request(&bus.lead, &task(&bus.helper, "lost", "Label every pot"));
    std::fs::write(
        &bus.lose,
        format!("*notes.create --place *{}*", marker(delivery)),
    )
    .unwrap();
    let run = bus.send(&lost);
    std::fs::remove_file(&bus.lose).unwrap();
    assert_eq!(run.reply["state"], "unknown", "{}", run.reply);
    assert_eq!((bus.count(journal), bus.count(delivery)), (3, 5));
    let run = bus.send(&lost);
    assert_eq!(run.reply["state"], "done", "{}", run.reply);
    assert_eq!(run.reply["refs"].as_array().unwrap().len(), 2);
    assert_eq!((bus.count(journal), bus.count(delivery)), (3, 6));
    let silent = bus.request(&bus.lead, &task(&bus.helper, "silent", "Sow"));
    std::fs::write(
        &bus.lose,
        format!("*notes.list --place *{}*", marker(delivery)),
    )
    .unwrap();
    let run = bus.send(&silent);
    std::fs::remove_file(&bus.lose).unwrap();
    assert_eq!(run.reply["state"], "unknown", "{}", run.reply);
    assert!(writes(&run).is_empty());
    assert_eq!((bus.count(journal), bus.count(delivery)), (3, 6));
}

/// A reader's `new` answers their unread deliveries in broker order, the same on every call, and
/// asks its release last. Another seat, a stale source, a stop or an input is refused.
fn reading(bus: &Bus, ask: &[Value]) -> (Value, Value) {
    let (read, profile) = bus.read(&bus.helper, &ask[1]["note"]);
    let run = bus.run(&bus.helper, &profile, "new", &read, &[]);
    assert_eq!(run.reply["state"], "done", "{}", run.reply);
    assert_eq!(run.gos, 1);
    assert_eq!(run.calls.last().map(String::as_str), Some("go"));
    let refs = run.reply["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 6);
    let asked: Vec<_> = ask.iter().map(|part| part["note"].clone()).collect();
    assert_eq!(refs[..3], asked[..]);
    assert_eq!(
        bus.run(&bus.helper, &profile, "new", &read, &[]).reply,
        run.reply
    );
    refused(&bus.run(&bus.helper, &bus.profile, "new", &read, &[]));
    refused(&bus.run(&bus.lead, &profile, "new", &read, &[]));
    refused(&bus.run(&bus.helper, &profile, "new", &read, &["stop"]));
    let mut stale = read.clone();
    stale["revision"] = json!("stale");
    refused(&bus.run(&bus.helper, &profile, "new", &stale, &[]));
    let mut asking = read.clone();
    asking["input"] = json!({"more":true});
    refused(&bus.run(&bus.helper, &profile, "new", &asking, &[]));
    (read, profile)
}

/// A reply goes between the two people of the delivery it names and keeps its thread; a cancel
/// comes from the lead who delegated, and only part 1 of a delivery is named.
fn threads(bus: &Bus, ask: &[Value]) {
    let thread = &ask[0]["thread"];
    let late = follow("reply", &bus.lead, "late", &ask[1]["id"], "Soon");
    refused(&bus.send(&bus.request(&bus.helper, &late)));
    let outside = follow("reply", &bus.lead, "outside", &ask[0]["id"], "Hi");
    refused(&bus.send(&bus.request(&bus.stranger, &outside)));
    let reply = follow(
        "reply",
        &bus.lead,
        "answer",
        &ask[0]["id"],
        "Six days at most",
    );
    let run = bus.send(&bus.request(&bus.helper, &reply));
    assert_eq!(run.reply["state"], "done", "{}", run.reply);
    let mut text = String::new();
    for (at, note) in run.reply["refs"].as_array().unwrap().iter().enumerate() {
        let body = bus.delivered(&bus.lead, note);
        assert_eq!(
            (&body["actor"], &body["to"]),
            (&bus.helper.id, &bus.lead.id)
        );
        assert_eq!((&body["thread"], &body["part"]), (thread, &json!(at + 1)));
        text.push_str(body["text"].as_str().unwrap());
    }
    assert_eq!(text, "Six days at most");
    let wrong = follow("cancel", &bus.lead, "no", &ask[0]["id"], "Stop");
    refused(&bus.send(&bus.request(&bus.helper, &wrong)));
    let cancel = follow("cancel", &bus.helper, "halt", &ask[0]["id"], "Halt");
    let run = bus.send(&bus.request(&bus.lead, &cancel));
    assert_eq!(run.reply["state"], "done", "{}", run.reply);
    let body = bus.delivered(&bus.helper, &run.reply["refs"][0]);
    assert_eq!((&body["actor"], &body["thread"]), (&bus.lead.id, thread));
    assert_eq!(body["text"], "Halt");
}

/// Each budget refuses before anything is written. The lead kit's own names of two budgets come
/// before their older spelling, which is read only without them.
fn budgets(bus: &Bus, ask: &[Value]) {
    let frame = bus.request(&bus.lead, &task(&bus.helper, "more", "Thin seedlings"));
    let limits = [
        ("tasks_per_day", 3),
        ("writes_per_minute", 1),
        ("pending_per_receiver", 4),
    ];
    for (key, value) in limits {
        let mut limited = frame.clone();
        limited["settings"]["bus"][key] = json!(value);
        refused(&bus.send(&limited));
    }
    let again = follow("reply", &bus.lead, "again", &ask[0]["id"], "Also");
    let mut daily = bus.request(&bus.helper, &again);
    daily["settings"]["bus"]["messages_per_day"] = json!(1);
    refused(&bus.send(&daily));
    // A full queue never keeps the lead from taking a task back.
    let stop = follow("cancel", &bus.helper, "stop", &ask[0]["id"], "Stop");
    let mut full = bus.request(&bus.lead, &stop);
    full["settings"]["bus"]["pending_per_receiver"] = json!(1);
    assert_eq!(bus.send(&full).reply["state"], "done");
    let mut catalogue = frame.clone();
    catalogue["settings"]["bus"]["max_parts"] = json!(1);
    refused(&bus.send(&catalogue));
    let budget = catalogue["settings"]["bus"].as_object_mut().unwrap();
    for (older, own) in [
        ("parts", "max_parts"),
        ("writes_per_minute", "writes_per_min"),
    ] {
        let value = budget.remove(older).unwrap();
        budget.insert(own.into(), value);
    }
    let run = bus.send(&catalogue);
    assert_eq!(run.reply["state"], "done", "{}", run.reply);
    assert_eq!(run.reply["refs"].as_array().unwrap().len(), 2);
}

/// A mark names the last part of a delivery to its sender, with no words, and lands in their own
/// delivery scope; `new` then answers what came after the furthest delivery marked.
fn marks(bus: &Bus, ask: &[Value], read: &Value, profile: &Value) {
    let unread = |count: usize| {
        let run = bus.run(&bus.helper, profile, "new", read, &[]);
        assert_eq!(run.reply["state"], "done", "{}", run.reply);
        assert_eq!(
            run.reply["refs"].as_array().unwrap().len(),
            count,
            "{}",
            run.reply
        );
        run.reply["refs"].as_array().unwrap().clone()
    };
    let before = unread(10);
    let last = &ask[2]["id"];
    let early = follow("mark", &bus.helper, "early", &ask[1]["id"], "");
    refused(&bus.send(&bus.request(&bus.helper, &early)));
    for (key, value) in [("to", bus.lead.id.clone()), ("text", json!("seen"))] {
        let mut wrong = follow("mark", &bus.helper, "wrong", last, "");
        wrong[key] = value;
        refused(&bus.send(&bus.request(&bus.helper, &wrong)));
    }
    let theirs = follow("mark", &bus.lead, "theirs", last, "");
    refused(&bus.send(&bus.request(&bus.lead, &theirs)));
    let seen = follow("mark", &bus.helper, "seen", last, "");
    let run = bus.send(&bus.request(&bus.helper, &seen));
    assert_eq!(run.reply["state"], "done", "{}", run.reply);
    let body = bus.delivered(&bus.helper, &run.reply["refs"][0]);
    assert_eq!(
        (&body["actor"], &body["to"]),
        (&bus.helper.id, &bus.helper.id)
    );
    assert_eq!((&body["text"], &body["parts"]), (&json!(""), &json!(1)));
    assert_eq!(unread(7), before[3..]);
    // The furthest delivery marked holds, whatever order the marks came in.
    let id_of = |note: &Value| bus.delivered(&bus.helper, note)["id"].clone();
    let newest = follow("mark", &bus.helper, "newest", &id_of(&before[9]), "");
    assert_eq!(
        bus.send(&bus.request(&bus.helper, &newest)).reply["state"],
        "done"
    );
    assert!(unread(0).is_empty());
    let older = follow("mark", &bus.helper, "older", &id_of(&before[3]), "");
    assert_eq!(
        bus.send(&bus.request(&bus.helper, &older)).reply["state"],
        "done"
    );
    assert!(unread(0).is_empty());
}

#[test]
fn kit_piece() {
    let bus = Bus::start();
    refusals(&bus);
    let ask = delegated(&bus);
    interrupted(&bus);
    let (read, profile) = reading(&bus, &ask);
    threads(&bus, &ask);
    budgets(&bus, &ask);
    marks(&bus, &ask, &read, &profile);
}
