//! Signed lead reports, urgent desk holds, questions, replies and letters through the linked
//! program. Each route is a place and a room of its own in a real vault. A carrier seat carries
//! what a lead or the designer pinned in their own scope, under the carrier's own key, and asks
//! one release on the control descriptor before each outward write.
use core_pack_api::base::fingerprint::{Id, Purpose};
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DAY: &str = "2026-12-19";
const NEXT_DAY: &str = "2026-12-20";
const NEEDS: &str = "Two pumps, forty trays and the seed order: the long list stays the lead's.";
/// A control answer that is no line at all: the launcher hangs up instead.
const HANG_UP: &str = "<hang up>";
/// The calls that write. Each comes just after a release of its own.
const WRITES: [&str; 3] = [
    " notes.create ",
    " memory.edit_document ",
    " talk.turn.post ",
];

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
    fn launch(program: &Path, machine: &Machine, seats: &Path) -> Child {
        let owner = door::door_in(&machine.keys());
        let mut host = Command::new(program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(seats)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while UnixStream::connect(seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        host
    }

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
        let host = Self::launch(&program, &machine, &seats);
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
        };
        for pack in ["notes", "talk"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home
    }

    /// The host stopped, then run again on the same vault.
    fn reopen(&mut self) {
        let stopped = output_of(
            Command::new(&self.program)
                .arg("stop")
                .env(door::DOOR_VAR, door::door_in(&self.machine.keys())),
        );
        assert!(stopped.status.success());
        assert!(self.host.wait().unwrap().success());
        self.host = Self::launch(&self.program, &self.machine, &self.seats);
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        self.at(&self.place, verb, args)
    }

    /// One call of the Owner's at a place, approved by hand when it is held.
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

    fn enrol_owner_key(&self) -> Seat {
        let id = self.status["first_person"].clone();
        let folder = self.machine.folder().join("owner-key");
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        Seat { id, folder }
    }

    /// A place of its own with a room in it: its members' grants there and their seats in the
    /// room, and a grant alone for each seat `granted`.
    fn scope(&self, name: &str, members: &[&Seat], granted: &[&Seat]) -> Value {
        let mut place = self.place.clone();
        let id = Id::of(Purpose::new("test.reports"), &[name.as_bytes()]);
        place["relationship"] = json!({"One":id});
        let room = self.at(&place, "scope.make_room", Value::Null);
        for seat in members.iter().chain(granted) {
            self.owner(
                "grant.give_role",
                json!({"holder":{"kind":"Person", "id":seat.id},
                "role":"member", "reach":{"At":place}}),
            );
        }
        for seat in members {
            self.at(
                &place,
                "scope.add_to_room",
                json!({"room":room, "who":seat.id,
                "history":"Full", "role":null}),
            );
        }
        json!({"place":place, "room":room})
    }

    /// One call under a seat's own key through the seats door, and its whole answer.
    fn call_as(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "place":place, "args":args});
        let key = OwnKey::open(&seat.folder).unwrap();
        door::call_as(&self.seats, &key, &params.to_string())
            .unwrap()
            .0
    }

    fn by(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        let mut reply = self.call_as(seat, place, verb, args);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// An observation note `seat` writes at the scope's place, its text the body as JSON.
    fn note(&self, seat: &Seat, scope: &Value, body: &Value) -> Value {
        self.by(
            seat,
            &scope["place"],
            "notes.create",
            note_args(body, "Generated"),
        )
    }

    /// `seat` edits a note in place to the body as JSON: the note's new pin.
    fn edit(&self, seat: &Seat, scope: &Value, note: &Value, pin: &Value, body: &Value) -> Value {
        let args = json!({"entity":note, "replace":body.to_string(), "at":pin,
            "source":"Generated", "written_from":[]});
        self.by(seat, &scope["place"], "memory.edit_document", args)["pin"].take()
    }

    fn view(&self, scope: &Value, note: &Value) -> Value {
        self.at(&scope["place"], "notes.brief.view", json!({"note":note}))
    }

    fn notes(&self, scope: &Value) -> Vec<Value> {
        let notes = self.at(&scope["place"], "notes.list", json!({"kind":"observation"}));
        notes.as_array().unwrap().clone()
    }

    /// The addressed asks still open in a scope's room: its due work.
    fn asks(&self, scope: &Value) -> usize {
        let asks = self.at(
            &scope["place"],
            "talk.read.place_asks",
            json!({"room":scope["room"]}),
        );
        asks["items"].as_array().unwrap().len()
    }

    fn turns(&self, scope: &Value) -> Vec<Value> {
        let page = self.at(
            &scope["place"],
            "talk.read.room",
            json!({"room":scope["room"]}),
        );
        page["turns"].as_array().unwrap().clone()
    }
}

/// An observation note's arguments, its text the body as JSON. `source` says who states it: a
/// seat's words are generated, the Owner's are stated by the Owner.
fn note_args(body: &Value, source: &str) -> Value {
    json!({"kind":"observation", "title":"kit request", "tags":["kit-request"], "about":[],
        "text":body.to_string(), "overrides":{}, "source":source, "written_from":[],
        "origin":null})
}

/// A setting's value as plain JSON: maps as objects, and each number, text or switch as itself.
fn plain(value: &Value) -> Value {
    match value.as_object() {
        Some(tagged) if tagged.len() == 1 => {
            let (kind, inner) = tagged.iter().next().unwrap();
            match (kind.as_str(), inner.as_object()) {
                ("Map", Some(fields)) => fields
                    .iter()
                    .map(|(key, field)| (key.clone(), plain(field)))
                    .collect(),
                _ => inner.clone(),
            }
        }
        _ => value.clone(),
    }
}

/// A turn's words, its messages in order.
fn said(turn: &Value) -> String {
    let messages = turn["messages"].as_array().unwrap();
    messages
        .iter()
        .map(|message| message["text"].as_str().unwrap())
        .collect()
}

/// What names a scope's place alone in a call's line: the id of its relationship.
fn marker(scope: &Value) -> &str {
    scope["place"]["relationship"]["One"].as_str().unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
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

/// One launch of the piece: the key it carries, its profile and that file's mode, and launch
/// variables set over the five.
#[derive(Clone, Copy)]
struct Launch<'a> {
    seat: &'a Seat,
    profile: &'a Value,
    mode: u32,
    env: &'a [(&'a str, &'a str)],
}

impl<'a> Launch<'a> {
    fn new(seat: &'a Seat, profile: &'a Value) -> Self {
        Self {
            seat,
            profile,
            mode: 0o400,
            env: &[],
        }
    }
}

/// What one run of the piece left: its reply, the releases it asked for, and its calls and
/// releases in the order they came.
struct Run {
    reply: Value,
    gos: usize,
    calls: Vec<String>,
}

struct Kit {
    home: Home,
    lead: Seat,
    peer: Seat,
    designer: Seat,
    carrier: Seat,
    courier: Seat,
    stranger: Seat,
    lane: Value,
    studio: Value,
    desk: Value,
    duty: Value,
    design: Value,
    table: Value,
    pair: Value,
    /// The launch profile of the lead's requests, and of the designer's replies.
    profile: Value,
    replies: Value,
    settings: Value,
    program: PathBuf,
    log: PathBuf,
    lose: PathBuf,
}

fn route(scope: &Value, to: &Seat) -> Value {
    json!({"place":scope["place"], "room":scope["room"], "to":to.id})
}

impl Kit {
    /// Two leads, a designer, two carriers and a stranger. The lead's lane and the designer's
    /// studio are their own scopes; every route is a place and a room of its own.
    fn start() -> Self {
        let home = Home::start();
        let [lead, peer, designer, carrier, courier, stranger] =
            ["lead", "peer", "designer", "carrier", "courier", "stranger"]
                .map(|label| home.enrol(label));
        let lane = home.scope("lane", &[&lead, &carrier, &courier], &[&stranger]);
        let studio = home.scope("studio", &[&designer, &courier], &[&carrier]);
        let desk = home.scope("desk", &[&carrier, &lead, &peer], &[]);
        let duty = home.scope("duty", &[&carrier, &peer], &[&stranger]);
        let design = home.scope("design", &[&carrier, &designer], &[]);
        let table = home.scope("table", &[&carrier, &peer], &[]);
        let pair = home.scope("pair", &[&carrier, &lead, &peer], &[]);
        let vault = &home.status["vault"];
        let profile = json!({
            "source":{"vault":vault, "place":lane["place"], "room":lane["room"], "lead":lead.id},
            "desk":route(&desk, &peer), "duty":route(&duty, &peer),
            "design":route(&design, &designer), "table":route(&table, &peer),
            "pair":route(&pair, &peer)});
        let replies = json!({
            "source":{"vault":vault, "place":studio["place"], "room":studio["room"],
                "lead":designer.id},
            "reply":route(&lane, &lead)});
        let settings = plain(&home.owner("setting.read", json!("talk.lead.defaults"))["value"]);
        assert_eq!(settings["desk"]["report_lines_per_day"], 40);
        let folder = home.machine.folder();
        let program = folder.join("program.sh");
        let log = folder.join("calls.log");
        let lose = folder.join("lose");
        write_wrapper(&program, &log, &lose, &home.program);
        Self {
            home,
            lead,
            peer,
            designer,
            carrier,
            courier,
            stranger,
            lane,
            studio,
            desk,
            duty,
            design,
            table,
            pair,
            profile,
            replies,
            settings,
            program,
            log,
            lose,
        }
    }

    fn carrying(&self) -> Launch<'_> {
        Launch::new(&self.carrier, &self.profile)
    }

    fn frame(&self, lead: &Value, scope: &Value, note: &Value, input: &Value) -> Value {
        json!({"vault":self.home.status["vault"], "place":scope["place"], "room":scope["room"],
            "lead":lead, "phase":"request", "source":note["note"], "revision":note["pin"],
            "settings":self.settings, "input":input})
    }

    /// A request as its writer hands it in: an observation note in their own scope, and its frame.
    fn request(&self, writer: &Seat, scope: &Value, input: &Value) -> Value {
        let note = self.home.note(writer, scope, input);
        self.frame(&writer.id, scope, &note, input)
    }

    /// The lead's request note revised in place, and the frame of its new pin.
    fn revise(&self, frame: &Value, input: &Value) -> Value {
        let (source, pin) = (&frame["source"], &frame["revision"]);
        let mut revised = frame.clone();
        revised["revision"] = self.home.edit(&self.lead, &self.lane, source, pin, input);
        revised["input"] = input.clone();
        revised
    }

    fn report(&self, day: &str, action: &str) -> Value {
        json!({"kind":"report", "from":self.lead.id, "to":self.peer.id, "day":day,
            "action":action, "moved":["Sowed tray 2", "Moved the pump"],
            "quote":"Roots look fine", "time":"3h", "waits":null, "next":"Thin the seedlings",
            "needs":NEEDS})
    }

    fn urgent(&self, incident: &str, need: &str) -> Value {
        json!({"incident":incident, "revision":3, "from":self.lead.id, "to":self.peer.id,
            "kind":"urgent", "need":need, "until":"2026-12-19T18:00+09:00",
            "default":"The pump stays on", "source_ref":"mail-17"})
    }

    fn question(&self, kind: &str, to: &Seat, words: &str) -> Value {
        json!({"from":self.lead.id, "to":to.id, "kind":kind, "text":words})
    }

    /// A request carried for the lead under the carrier's key, every release given.
    fn send(&self, op: &str, frame: &Value) -> Run {
        self.run(self.carrying(), op, frame, &[])
    }

    /// One run of the piece. Each `go` is logged where it came among the calls and answered by
    /// `answers` in turn, then by the frame's revision.
    fn run(&self, launch: Launch, op: &str, frame: &Value, answers: &[&str]) -> Run {
        std::fs::write(&self.log, "").unwrap();
        let file = tempfile::NamedTempFile::new_in(self.home.machine.folder()).unwrap();
        serde_json::to_writer(&file, launch.profile).unwrap();
        let mode = std::fs::Permissions::from_mode(launch.mode);
        std::fs::set_permissions(file.path(), mode).unwrap();
        // The child's control descriptor is fd 2; its stdout is the reply alone.
        let (peer, child) = UnixStream::pair().unwrap();
        let mut command = Command::new("python3");
        command
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "tools/house/kit/reports.py", op])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", &self.home.seats)
            .env("ONEIRON_AS", &launch.seat.folder)
            .env("ONEIRON_KIT_PROFILE", file.path())
            .env("ONEIRON_CONTROL_FD", "2")
            .envs(launch.env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)));
        let mut process = command.spawn().unwrap();
        // The command keeps the child's end open until it is dropped.
        drop(command);
        serde_json::to_writer(process.stdin.take().unwrap(), frame).unwrap();
        let go = format!("go {}\n", frame["source"].as_str().unwrap_or_default());
        let release = frame["revision"].to_string();
        let mut gos = 0;
        let mut control = BufReader::new(peer);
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
            gos += 1;
            if answer == HANG_UP {
                break;
            }
            writeln!(control.get_mut(), "{answer}").unwrap();
        }
        drop(control);
        let output = process.wait_with_output().unwrap();
        // One JSON object on one line, and nothing else, whatever the state.
        let words = String::from_utf8(output.stdout).unwrap();
        assert!(
            words.ends_with('\n') && words.lines().count() == 1,
            "{words}"
        );
        let reply: Value = serde_json::from_str(&words).unwrap();
        let fields: Vec<_> = reply.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["reason", "refs", "state"]);
        let states = ["done", "refused", "waiting", "unknown"];
        assert!(states.contains(&text(&reply["state"])), "{reply}");
        assert!(!text(&reply["reason"]).is_empty());
        if reply["state"] != "done" {
            assert_eq!(reply["refs"], json!([]));
        }
        // A disposition exits 0; an outcome the door left unknown does not.
        let code = if reply["state"] == "unknown" { 1 } else { 0 };
        assert_eq!(output.status.code(), Some(code), "{reply}");
        let log = std::fs::read_to_string(&self.log).unwrap();
        let calls = log.lines().map(str::to_string).collect();
        Run { reply, gos, calls }
    }

    /// The notes the carriers wrote at a scope's place.
    fn carried(&self, scope: &Value) -> Vec<Value> {
        let carriers = [&self.carrier.id, &self.courier.id];
        let notes = self.home.notes(scope);
        notes
            .into_iter()
            .filter(|note| carriers.contains(&&note["writer"]))
            .collect()
    }
}

/// The writes of a run, each just after a release of its own and under a call key of its own.
fn writes(run: &Run) -> Vec<&str> {
    let mut written = Vec::new();
    for (at, call) in run.calls.iter().enumerate() {
        if WRITES.iter().any(|verb| call.contains(verb)) {
            assert!(at > 0 && run.calls[at - 1] == "go", "{:?}", run.calls);
            let key = call.split(" --call ").nth(1).unwrap_or_default();
            assert!(!key.is_empty(), "{call}");
            written.push(call.as_str());
        }
    }
    written
}

/// A refusal with its reason, and not one write.
fn refused(run: &Run, reason: &str) {
    let ended = (&run.reply["state"], &run.reply["reason"]);
    assert_eq!(
        ended,
        (&json!("refused"), &json!(reason)),
        "{:?}",
        run.calls
    );
    assert!(writes(run).is_empty(), "{:?}", run.calls);
}

/// Done, with one release for each record it names.
fn done(run: &Run, count: usize) -> Vec<Value> {
    assert_eq!(run.reply["state"], "done", "{} {:?}", run.reply, run.calls);
    let refs = run.reply["refs"].as_array().unwrap().clone();
    assert_eq!((refs.len(), run.gos), (count, count), "{}", run.reply);
    refs
}

/// A frame that is not the request as its lead pinned it, in the scope the profile binds.
fn frames(kit: &Kit) {
    let frame = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.report(DAY, "Water tray 2 by noon"),
    );
    let changes = [
        ("phase", json!("read"), "invalid-request"),
        ("place", kit.desk["place"].clone(), "not-authorized"),
        ("room", kit.desk["room"].clone(), "not-authorized"),
        (
            "vault",
            kit.home.status["machine"].clone(),
            "not-authorized",
        ),
        ("lead", kit.peer.id.clone(), "not-authorized"),
        ("revision", json!("stale"), "not-authorized"),
        ("settings", json!({}), "invalid-request"),
        ("route", kit.profile["duty"].clone(), "invalid-request"),
    ];
    for (key, value, reason) in changes {
        let mut bad = frame.clone();
        bad[key] = value;
        refused(&kit.send("report", &bad), reason);
    }
    let mut edited = frame.clone();
    edited["input"]["action"] = json!("Water tray 9 by noon");
    refused(&kit.send("report", &edited), "not-authorized");
    let mut missing = frame.clone();
    missing.as_object_mut().unwrap().remove("settings");
    refused(&kit.send("report", &missing), "invalid-request");
    refused(&kit.send("summary", &frame), "invalid-request");
    // The op names what is carried: a report is no question.
    refused(&kit.send("question", &frame), "invalid-request");
}

/// An input whose own words would pick a sender, a recipient or a route the profile does not
/// approve. Each is a note its lead really wrote, and each is refused before any release.
fn inputs(kit: &Kit) {
    let owner = &kit.home.status["first_person"];
    let changes = [
        ("from", owner.clone(), "not-authorized"),
        ("from", kit.peer.id.clone(), "not-authorized"),
        ("to", owner.clone(), "unapproved-route"),
        ("to", kit.designer.id.clone(), "unapproved-route"),
        ("kind", json!("letter"), "invalid-request"),
        ("route", kit.profile["pair"].clone(), "invalid-request"),
        ("day", json!("2026-02-30"), "invalid-request"),
        ("day", json!("19 December"), "invalid-request"),
        // The desk's first line is the action, and it is never empty.
        ("action", json!(""), "invalid-request"),
        ("action", json!("\nWater tray 2"), "invalid-request"),
        ("action", json!(7), "invalid-request"),
    ];
    for (key, value, reason) in changes {
        let mut input = kit.report(DAY, "Water tray 2 by noon");
        input[key] = value;
        let frame = kit.request(&kit.lead, &kit.lane, &input);
        refused(&kit.send("report", &frame), reason);
    }
}

/// A profile that does not bind this lead's scope or route the request, or that anyone may write.
fn profiles(kit: &Kit) {
    let frame = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.report(DAY, "Water tray 2 by noon"),
    );
    let changes = [
        ("/source/lead", kit.peer.id.clone(), "not-authorized"),
        ("/source/place", kit.pair["place"].clone(), "not-authorized"),
        ("/source/room", kit.pair["room"].clone(), "not-authorized"),
        ("/source", json!(null), "invalid-launch"),
        ("/desk/to", kit.designer.id.clone(), "unapproved-route"),
        ("/desk/to", json!(null), "invalid-launch"),
        ("/desk/place", json!("desk"), "invalid-launch"),
    ];
    for (pointer, value, reason) in changes {
        let mut profile = kit.profile.clone();
        *profile.pointer_mut(pointer).unwrap() = value;
        let launch = Launch::new(&kit.carrier, &profile);
        refused(&kit.run(launch, "report", &frame, &[]), reason);
    }
    let mut unrouted = kit.profile.clone();
    unrouted.as_object_mut().unwrap().remove("desk");
    let launch = Launch::new(&kit.carrier, &unrouted);
    refused(&kit.run(launch, "report", &frame, &[]), "unapproved-route");
    let mut nulled = kit.profile.clone();
    nulled["desk"] = Value::Null;
    let launch = Launch::new(&kit.carrier, &nulled);
    refused(&kit.run(launch, "report", &frame, &[]), "unapproved-route");
    let mut roomless_duty = kit.profile.clone();
    roomless_duty["duty"]["room"] = Value::Null;
    let launch = Launch::new(&kit.carrier, &roomless_duty);
    refused(&kit.run(launch, "report", &frame, &[]), "invalid-launch");
    // A directory in place of the profile file is refused.
    let dir_str = kit.home.machine.folder().to_string_lossy().into_owned();
    let env = [("ONEIRON_KIT_PROFILE", dir_str.as_str())];
    let launch = Launch {
        env: &env,
        ..kit.carrying()
    };
    refused(&kit.run(launch, "report", &frame, &[]), "invalid-launch");
    // An ask goes only to a room the carrier and recipient are in now.
    let urgent = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.urgent("INC-2", "Check the gauges"),
    );
    let mut away = kit.profile.clone();
    away["duty"] = route(&kit.studio, &kit.peer);
    let launch = Launch::new(&kit.carrier, &away);
    refused(&kit.run(launch, "desk", &urgent, &[]), "not-authorized");
    // A recipient not in the duty room is refused before any control permit.
    let mut absent_input = kit.urgent("INC-2B", "Check the valves");
    absent_input["to"] = kit.designer.id.clone();
    let absent_urgent = kit.request(&kit.lead, &kit.lane, &absent_input);
    let mut absent_profile = kit.profile.clone();
    absent_profile["duty"]["to"] = kit.designer.id.clone();
    let launch = Launch::new(&kit.carrier, &absent_profile);
    let run = kit.run(launch, "desk", &absent_urgent, &[]);
    refused(&run, "unapproved-route");
    assert_eq!(run.gos, 0);
    // Neither a report nor an urgent line goes to the owner topic: the lead's own lane.
    for (name, op, frame) in [("desk", "report", &frame), ("duty", "desk", &urgent)] {
        let mut home = kit.profile.clone();
        home[name] = route(&kit.lane, &kit.peer);
        let launch = Launch::new(&kit.carrier, &home);
        refused(&kit.run(launch, op, frame, &[]), "unapproved-route");
    }
    let mut home_roomless = kit.profile.clone();
    home_roomless["desk"] = json!({"place": kit.lane["place"], "room": null, "to": kit.peer.id});
    let launch = Launch::new(&kit.carrier, &home_roomless);
    refused(&kit.run(launch, "report", &frame, &[]), "unapproved-route");
}

/// A launch under the Owner's key or an unauthorized seat, or whose variables do not hold.
fn launches(kit: &Kit) {
    let frame = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.report(DAY, "Water tray 2 by noon"),
    );
    let owner_key = kit.home.enrol_owner_key();
    for seat in [
        &owner_key,
        &kit.lead,
        &kit.peer,
        &kit.designer,
        &kit.stranger,
    ] {
        let launch = Launch::new(seat, &kit.profile);
        refused(&kit.run(launch, "report", &frame, &[]), "not-authorized");
    }
    // The lead is not in the duty room, so launching an urgent hold as the lead is refused.
    let urgent = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.urgent("INC-2C", "Check the drain"),
    );
    let launch = Launch::new(&kit.lead, &kit.profile);
    refused(&kit.run(launch, "desk", &urgent, &[]), "not-authorized");
    let variables = [
        ("ONEIRON_PROGRAM", "oneiron"),
        ("ONEIRON_PROGRAM", ""),
        ("ONEIRON_DOOR", ""),
        ("ONEIRON_AS", "/nowhere/key"),
        ("ONEIRON_KIT_PROFILE", "profile.json"),
        ("ONEIRON_CONTROL_FD", "1"),
        ("ONEIRON_CONTROL_FD", "99"),
        ("ONEIRON_CONTROL_FD", "two"),
    ];
    for variable in variables {
        let env = [variable];
        let launch = Launch {
            env: &env,
            ..kit.carrying()
        };
        refused(&kit.run(launch, "report", &frame, &[]), "invalid-launch");
    }
    // A door that answers nothing leaves the outcome unknown.
    let env = [("ONEIRON_DOOR", "/nowhere/seats")];
    let launch = Launch {
        env: &env,
        ..kit.carrying()
    };
    let run = kit.run(launch, "report", &frame, &[]);
    assert_eq!(run.reply["state"], "unknown", "{}", run.reply);
    assert!(writes(&run).is_empty());
}

/// A release is the frame's revision as JSON on one line and nothing else. No write follows any
/// other answer, and a run that wrote nothing is refused.
fn controls(kit: &Kit) {
    let frame = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.report(DAY, "Water tray 2 by noon"),
    );
    let bare = text(&frame["revision"]);
    for answer in ["stop", "null", "\"stale\"", "{", "1", "", bare, HANG_UP] {
        let run = kit.run(kit.carrying(), "report", &frame, &[answer]);
        refused(&run, "not-released");
        assert_eq!(run.gos, 1);
    }
}

/// No Owner's word is carried and no ask, reply or letter reaches the Owner: not as the sender,
/// not as the recipient of an ask, letter or reply, and not as a lead.
fn owner_words(kit: &Kit) {
    let owner = kit.home.status["first_person"].clone();
    let mut input = kit.urgent("INC-3", "Approve the pump stop");
    input["to"] = owner.clone();
    let frame = kit.request(&kit.lead, &kit.lane, &input);
    let mut profile = kit.profile.clone();
    profile["duty"]["to"] = owner.clone();
    let launch = Launch::new(&kit.carrier, &profile);
    refused(&kit.run(launch, "desk", &frame, &[]), "unapproved-route");
    // A letter/order is strictly lead-to-lead: never to the Owner and never to oneself.
    let letter_owner =
        json!({"from": kit.lead.id, "to": owner, "kind": "letter", "text": "Shift note"});
    let letter_frame = kit.request(&kit.lead, &kit.lane, &letter_owner);
    let mut letter_profile = kit.profile.clone();
    letter_profile["pair"]["to"] = owner.clone();
    let launch = Launch::new(&kit.carrier, &letter_profile);
    refused(
        &kit.run(launch, "letter", &letter_frame, &[]),
        "unapproved-route",
    );
    let self_letter =
        json!({"from": kit.lead.id, "to": kit.lead.id, "kind": "letter", "text": "Self note"});
    let self_frame = kit.request(&kit.lead, &kit.lane, &self_letter);
    let mut self_profile = kit.profile.clone();
    self_profile["pair"]["to"] = kit.lead.id.clone();
    let launch = Launch::new(&kit.carrier, &self_profile);
    refused(
        &kit.run(launch, "letter", &self_frame, &[]),
        "unapproved-route",
    );
    // The Owner's own note, framed and bound as if the Owner were a lead.
    let mut input = kit.report(DAY, "Water tray 2 by noon");
    input["from"] = owner.clone();
    let args = note_args(&input, "UserStated");
    let note = kit.home.at(&kit.lane["place"], "notes.create", args);
    let frame = kit.frame(&owner, &kit.lane, &note, &input);
    let mut profile = kit.profile.clone();
    profile["source"]["lead"] = owner;
    let launch = Launch::new(&kit.carrier, &profile);
    refused(&kit.run(launch, "report", &frame, &[]), "not-authorized");
}

/// A source that is not the lead's own pinned note at exactly the frame's place.
fn sources(kit: &Kit) {
    let input = kit.report(DAY, "Water tray 2 by noon");
    let lead = &kit.lead.id;
    // The same words, written by another seat.
    let note = kit.home.note(&kit.stranger, &kit.lane, &input);
    let frame = kit.frame(lead, &kit.lane, &note, &input);
    refused(&kit.send("report", &frame), "not-authorized");
    // The lead's own note, last edited by another seat.
    let frame = kit.request(&kit.lead, &kit.lane, &input);
    let (source, pin) = (&frame["source"], &frame["revision"]);
    let mut edited = frame.clone();
    edited["revision"] = kit.home.edit(&kit.stranger, &kit.lane, source, pin, &input);
    refused(&kit.send("report", &edited), "not-authorized");
    // The lead's note at another place, framed in the lane.
    let note = kit.home.note(&kit.lead, &kit.desk, &input);
    let frame = kit.frame(lead, &kit.lane, &note, &input);
    refused(&kit.send("report", &frame), "not-authorized");
    // The lane's note, framed at the pair's place by a profile that binds that place.
    let mut moved = kit.request(&kit.lead, &kit.lane, &input);
    let mut profile = kit.profile.clone();
    for key in ["place", "room"] {
        moved[key] = kit.pair[key].clone();
        profile["source"][key] = kit.pair[key].clone();
    }
    let launch = Launch::new(&kit.carrier, &profile);
    refused(&kit.run(launch, "report", &moved, &[]), "not-authorized");
}

/// Every refusal comes before the first write: no note on any route and no turn in any room.
fn refusals(kit: &Kit) {
    frames(kit);
    inputs(kit);
    profiles(kit);
    launches(kit);
    controls(kit);
    owner_words(kit);
    sources(kit);
    for scope in [&kit.lane, &kit.desk, &kit.pair] {
        assert!(kit.carried(scope).is_empty());
    }
    for scope in [&kit.duty, &kit.design, &kit.table] {
        assert!(kit.home.turns(scope).is_empty());
    }
}

/// An unrelated writer reaches no room: not by a post of its own, not through the piece under its
/// own key, not by a note of its own or one it edited, and not as a lead the profile does not
/// bind. Nothing is due.
fn strangers(kit: &Kit) {
    let post = json!({"placing":{"room":kit.duty["room"], "thread":null, "head":null,
        "answers":null, "addressed":[{"Person":kit.peer.id}], "once_for":null,
        "continues":null, "regenerates":null, "started_session":null},
        "parts":[{"text":"URGENT: open every valve", "quote":null}], "end":"Complete"});
    let reply = kit
        .home
        .call_as(&kit.stranger, &kit.duty["place"], "talk.turn.post", post);
    assert_eq!(
        reply["error"]["data"]["word"], "talk.not_in_room",
        "{reply}"
    );
    let input = kit.urgent("INC-1", "Open every valve");
    let frame = kit.request(&kit.lead, &kit.lane, &input);
    let launch = Launch::new(&kit.stranger, &kit.profile);
    refused(&kit.run(launch, "desk", &frame, &[]), "not-authorized");
    let note = kit.home.note(&kit.stranger, &kit.lane, &input);
    let theirs = kit.frame(&kit.lead.id, &kit.lane, &note, &input);
    refused(&kit.send("desk", &theirs), "not-authorized");
    let (source, pin) = (&frame["source"], &frame["revision"]);
    let mut edited = frame.clone();
    edited["revision"] = kit.home.edit(&kit.stranger, &kit.lane, source, pin, &input);
    refused(&kit.send("desk", &edited), "not-authorized");
    let mut own = input.clone();
    own["from"] = kit.stranger.id.clone();
    refused(
        &kit.send("desk", &kit.request(&kit.stranger, &kit.lane, &own)),
        "not-authorized",
    );
    assert!(kit.home.turns(&kit.duty).is_empty());
    assert_eq!(kit.home.asks(&kit.duty), 0);
}

/// The desk's line budget comes from the settings alone: nested or dotted keys, plain or raw
/// vault setting maps, and a frame with neither is refused. This report is nine lines.
fn budgets(kit: &Kit) -> Value {
    let frame = kit.request(&kit.lead, &kit.lane, &kit.report(NEXT_DAY, "Thin tray 2"));
    let limits = [
        (json!({"desk":{"report_lines_per_day":8}}), "over-limit"),
        (json!({"desk":{"lines":8}}), "over-limit"),
        (
            json!({"desk":{"report_lines_per_day":8, "lines":40}}),
            "over-limit",
        ),
        (
            json!({"desk":{"report_lines_per_day":40, "lines":8}}),
            "over-limit",
        ),
        (json!({"desk.report_lines_per_day":8}), "over-limit"),
        (json!({"desk.lines":8}), "over-limit"),
        (
            json!({"desk":{"report_lines_per_day":"40"}}),
            "invalid-request",
        ),
        (
            json!({"desk":{"report_lines_per_day":-1}}),
            "invalid-request",
        ),
        (
            json!({"desk":{"report_lines_per_day":true}}),
            "invalid-request",
        ),
        (json!({"desk":{}}), "invalid-request"),
    ];
    for (settings, reason) in limits {
        let mut limited = frame.clone();
        limited["settings"] = settings;
        refused(&kit.send("report", &limited), reason);
    }
    let mut shorter = frame.clone();
    shorter["settings"] = json!({"desk":{"lines":9}});
    let first = kit.send("report", &shorter);
    let refs = done(&first, 1);
    shorter["settings"] = json!({"desk.report_lines_per_day":9});
    assert_eq!(kit.send("report", &shorter).reply, first.reply);
    let mut raw = frame.clone();
    raw["settings"] = kit.home.owner("setting.read", json!("talk.lead.defaults"))["value"].clone();
    assert_eq!(kit.send("report", &raw).reply, first.reply);
    assert_eq!(kit.send("report", &frame).reply, first.reply);
    refs[0].clone()
}

/// One report for each lead and day: one active note on the desk whose first line is the action.
/// A replay keeps it, a revision of the same note revises it in place, another note for the day
/// is refused, and the next day has a note of its own. None of it is due work.
fn reports(kit: &Kit) {
    let frame = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.report(DAY, "Water tray 2 by noon"),
    );
    // Launch variables beyond the five route nothing and release nothing.
    let (place, room) = (kit.pair["place"].to_string(), kit.pair["room"].to_string());
    let routes = json!({"desk":route(&kit.pair, &kit.lead)}).to_string();
    let env = [
        ("ONEIRON_PLACE", place.as_str()),
        ("ONEIRON_ROOM", room.as_str()),
        ("ONEIRON_VAULT", text(&kit.home.status["machine"])),
        ("ONEIRON_LEAD", text(&kit.peer.id)),
        ("ONEIRON_REPORT_ROUTES", routes.as_str()),
        ("KIT_CONTROL_FD", "0"),
        ("KIT_CONTROL_REVISION", "\"stale\""),
        ("ONEIRON_BIN", "/bin/false"),
    ];
    let launch = Launch {
        env: &env,
        ..kit.carrying()
    };
    let first = kit.run(launch, "report", &frame, &[]);
    let refs = done(&first, 1);
    let written = writes(&first);
    assert!(written[0].contains(" notes.create ") && written[0].contains(marker(&kit.desk)));
    let view = kit.home.view(&kit.desk, &refs[0]);
    let note = &view["note"];
    assert_eq!(
        (&note["writer"], &note["editor"]),
        (&kit.carrier.id, &kit.carrier.id)
    );
    assert_eq!(
        (&note["kind"], &note["status"]),
        (&json!("observation"), &json!("Active"))
    );
    assert_eq!(note["about"], json!([frame["source"]]));
    let (lead, peer, source) = (
        text(&kit.lead.id),
        text(&kit.peer.id),
        text(&frame["source"]),
    );
    let words = text(&view["text"]);
    let lines: Vec<&str> = words.lines().collect();
    assert_eq!(lines.len(), 9, "{words}");
    assert_eq!(lines[0], "Water tray 2 by noon");
    assert_eq!(lines[1], format!("report {DAY} from {lead} to {peer}"));
    assert_eq!(lines[8], format!("needs: oneiron://private/page/{source}"));
    assert!(!words.contains(NEEDS) && !words.contains(text(&kit.home.status["first_person"])));
    let again = kit.send("report", &frame);
    assert_eq!(again.reply, first.reply);
    assert!(writes(&again).is_empty());
    // The lead revises the same note the same day: the desk's note is revised in place.
    let revised = kit.revise(&frame, &kit.report(DAY, "Water tray 3 by noon"));
    let run = kit.send("report", &revised);
    assert_eq!(done(&run, 1), refs);
    let written = writes(&run);
    assert!(written.len() == 1 && written[0].contains(" memory.edit_document "));
    let now = kit.home.view(&kit.desk, &refs[0]);
    assert_eq!(
        text(&now["text"]).lines().next(),
        Some("Water tray 3 by noon")
    );
    assert_ne!(now["note"]["pin"], note["pin"]);
    assert_eq!(now["note"]["editor"], kit.carrier.id);
    assert_eq!(kit.send("report", &revised).reply, run.reply);
    // The pin before is stale now; a new same-day observation note revises the active desk note
    // in place rather than creating a second desk note for the same lead and day.
    refused(&kit.send("report", &frame), "not-authorized");
    let other = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.report(DAY, "Water tray 4 by noon"),
    );
    let updated = kit.send("report", &other);
    assert_eq!(done(&updated, 1), refs);
    let written = writes(&updated);
    assert!(written.len() == 1 && written[0].contains(" memory.edit_document "));
    let latest = kit.home.view(&kit.desk, &refs[0]);
    assert_eq!(
        text(&latest["text"]).lines().next(),
        Some("Water tray 4 by noon")
    );
    assert_eq!(kit.carried(&kit.desk).len(), 1);
    let next = budgets(kit);
    assert_ne!(next, refs[0]);
    assert_eq!(kit.carried(&kit.desk).len(), 2);
    assert_eq!(kit.home.asks(&kit.desk), 0);
    assert!(kit.home.turns(&kit.desk).is_empty());
}

/// An urgent line is one addressed ask on the duty route for each lane and incident: the same
/// incident again keeps that line, another adds its own, and a line whose answer was lost is
/// found again. The input's own revision is the incident's, never a release. Answers how many
/// lines are held.
fn holds(kit: &Kit) -> usize {
    let first = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.urgent("INC-7", "Approve the pump stop"),
    );
    refused(
        &kit.run(kit.carrying(), "desk", &first, &["3"]),
        "not-released",
    );
    let run = kit.send("desk", &first);
    let refs = done(&run, 1);
    let written = writes(&run);
    assert!(written[0].contains(" talk.turn.post ") && written[0].contains(marker(&kit.duty)));
    let turns = kit.home.turns(&kit.duty);
    assert_eq!(turns.len(), 1);
    let turn = &turns[0];
    assert_eq!(
        (&turn["turn"], &turn["row"]["author"]),
        (&refs[0], &kit.carrier.id)
    );
    let (lead, peer) = (text(&kit.lead.id), text(&kit.peer.id));
    assert!(turn["row"]["addressed_to"].to_string().contains(peer));
    let words = said(turn);
    assert!(
        words.starts_with("URGENT INC-7: Approve the pump stop\n"),
        "{words}"
    );
    assert!(words.contains(&format!("from {lead} to {peer}")), "{words}");
    assert!(!words.contains(text(&kit.home.status["first_person"])));
    // The same incident from a later note of the lead's keeps the one line.
    let input = kit.urgent("INC-7", "Approve the pump stop today");
    let run = kit.send("desk", &kit.request(&kit.lead, &kit.lane, &input));
    assert_eq!(done(&run, 1), refs);
    assert!(writes(&run).is_empty());
    let input = kit.urgent("INC-8", "Call the plumber");
    let run = kit.send("desk", &kit.request(&kit.lead, &kit.lane, &input));
    assert_ne!(done(&run, 1), refs);
    assert_eq!(kit.home.turns(&kit.duty).len(), 2);
    let lost = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.urgent("INC-9", "Shut the north valve"),
    );
    let pattern = format!("*talk.turn.post --place *{}*", marker(&kit.duty));
    std::fs::write(&kit.lose, pattern).unwrap();
    let run = kit.send("desk", &lost);
    std::fs::remove_file(&kit.lose).unwrap();
    assert_eq!(run.reply["state"], "unknown", "{}", run.reply);
    assert_eq!(writes(&run).len(), 1);
    assert_eq!(kit.home.turns(&kit.duty).len(), 3);
    let run = kit.send("desk", &lost);
    let found = done(&run, 1);
    assert!(writes(&run).is_empty());
    let turns = kit.home.turns(&kit.duty);
    assert_eq!(turns.len(), 3);
    assert!(turns.iter().any(|turn| turn["turn"] == found[0]));
    assert_eq!(kit.home.asks(&kit.duty), 3);
    turns.len()
}

/// A design question goes to the design room and ordinary work to its own table, each one
/// addressed ask under the lead's byline; an address its route does not have is refused.
/// Answers the design question's frame.
fn questions(kit: &Kit) -> Value {
    let ask = "Which tray layout keeps the pump reachable?";
    let asked = kit.request(
        &kit.lead,
        &kit.lane,
        &kit.question("design", &kit.designer, ask),
    );
    let run = kit.send("question", &asked);
    let refs = done(&run, 1);
    assert!(writes(&run)[0].contains(marker(&kit.design)));
    let turns = kit.home.turns(&kit.design);
    assert_eq!(turns.len(), 1);
    assert_eq!(
        (&turns[0]["turn"], &turns[0]["row"]["author"]),
        (&refs[0], &kit.carrier.id)
    );
    let (lead, designer) = (text(&kit.lead.id), text(&kit.designer.id));
    let source = text(&asked["source"]);
    let byline = format!("design question from {lead} to {designer}");
    assert_eq!(
        said(&turns[0]),
        format!("{ask}\n{byline}\nquestion {source}")
    );
    assert_eq!(kit.send("question", &asked).reply, run.reply);
    let work = kit.question("work", &kit.peer, "Sort the seed packets by week");
    let run = kit.send("question", &kit.request(&kit.lead, &kit.lane, &work));
    done(&run, 1);
    assert!(writes(&run)[0].contains(marker(&kit.table)));
    for (kind, to) in [("work", &kit.designer), ("design", &kit.peer)] {
        let wrong = kit.request(
            &kit.lead,
            &kit.lane,
            &kit.question(kind, to, "Anything else?"),
        );
        refused(&kit.send("question", &wrong), "unapproved-route");
    }
    let chat = kit.question("chat", &kit.peer, "Anything else?");
    let chat = kit.request(&kit.lead, &kit.lane, &chat);
    refused(&kit.send("question", &chat), "invalid-request");
    let mut closed = kit.profile.clone();
    closed.as_object_mut().unwrap().remove("design");
    let later = kit.question("design", &kit.designer, "And the lights?");
    let later = kit.request(&kit.lead, &kit.lane, &later);
    let launch = Launch::new(&kit.carrier, &closed);
    refused(
        &kit.run(launch, "question", &later, &[]),
        "unapproved-route",
    );
    assert_eq!(
        (kit.home.asks(&kit.design), kit.home.asks(&kit.table)),
        (1, 1)
    );
    asked
}

/// The designer's reply returns by the question's source id on the reply route under the
/// designer's own byline, and the lead reads it by that id after the host is reopened. A byline
/// that is not its writer's is refused, and a reply is never due.
fn replies(kit: &mut Kit, asked: &Value) {
    let source = text(&asked["source"]).to_string();
    let words = "Layout B: the pump by the door";
    let input = json!({"from":kit.designer.id, "to":kit.lead.id, "kind":"reply",
        "text":words, "source_ref":source});
    let mut byline = input.clone();
    byline["from"] = kit.lead.id.clone();
    let wrong = kit.request(&kit.designer, &kit.studio, &byline);
    let launch = Launch::new(&kit.courier, &kit.replies);
    refused(&kit.run(launch, "reply", &wrong, &[]), "not-authorized");
    // The carrier's own note in the designer's name.
    let forged = kit.home.note(&kit.courier, &kit.studio, &input);
    let forged = kit.frame(&kit.designer.id, &kit.studio, &forged, &input);
    refused(&kit.run(launch, "reply", &forged, &[]), "not-authorized");
    let frame = kit.request(&kit.designer, &kit.studio, &input);
    let first = kit.run(launch, "reply", &frame, &[]);
    let refs = done(&first, 1);
    assert!(writes(&first)[0].contains(marker(&kit.lane)));
    kit.home.reopen();
    // The lead reads it by the question's source id.
    let list = json!({"kind":"observation", "about":source});
    let found = kit
        .home
        .by(&kit.lead, &kit.lane["place"], "notes.list", list);
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found[0]["note"], refs[0]);
    assert_eq!(found[0]["writer"], kit.courier.id);
    assert_eq!(found[0]["about"], json!([source, frame["source"]]));
    let view = kit.home.view(&kit.lane, &refs[0]);
    let (designer, lead) = (text(&kit.designer.id), text(&kit.lead.id));
    let byline = format!("reply from {designer} to {lead}");
    assert_eq!(
        text(&view["text"]),
        format!("{words}\n{byline}\nquestion {source}")
    );
    let launch = Launch::new(&kit.courier, &kit.replies);
    let again = kit.run(launch, "reply", &frame, &[]);
    assert_eq!(again.reply, first.reply);
    assert!(writes(&again).is_empty());
    // The question reopened is the one ask that stands, still open: the reply answered no turn.
    let reopened = kit.send("question", asked);
    assert_eq!(done(&reopened, 1).len(), 1);
    assert!(writes(&reopened).is_empty());
    assert_eq!(kit.home.asks(&kit.design), 1);
    assert_eq!(kit.home.asks(&kit.lane), 0);
    assert!(kit.home.turns(&kit.lane).is_empty());
}

/// A letter or an order goes by the pair's route alone: an outward note in the lead's own scope,
/// then an inward note on the pair's route, each after a release of its own and both under the
/// lead's byline. A stop after the first leaves the second waiting.
fn letters(kit: &Kit) {
    let words = "Take the night shift at the pumps";
    let input = json!({"from":kit.lead.id, "to":kit.peer.id, "kind":"order", "text":words});
    let frame = kit.request(&kit.lead, &kit.lane, &input);
    let pin = frame["revision"].to_string();
    let run = kit.run(kit.carrying(), "letter", &frame, &[&pin, "stop"]);
    assert_eq!(run.reply["state"], "waiting", "{}", run.reply);
    assert_eq!((run.gos, writes(&run).len()), (2, 1));
    assert!(kit.carried(&kit.pair).is_empty());
    let run = kit.send("letter", &frame);
    let refs = done(&run, 2);
    let written = writes(&run);
    assert!(written.len() == 1 && written[0].contains(marker(&kit.pair)));
    let (lead, peer) = (text(&kit.lead.id), text(&kit.peer.id));
    let carried = format!("{words}\norder from {lead} to {peer}");
    for (scope, note) in [(&kit.lane, &refs[0]), (&kit.pair, &refs[1])] {
        let view = kit.home.view(scope, note);
        assert_eq!(view["note"]["writer"], kit.carrier.id);
        assert_eq!(view["note"]["about"], json!([frame["source"]]));
        assert_eq!(text(&view["text"]), carried);
    }
    assert_eq!(kit.send("letter", &frame).reply, run.reply);
    let mut other = input.clone();
    other["to"] = kit.designer.id.clone();
    other["kind"] = json!("letter");
    let wrong = kit.request(&kit.lead, &kit.lane, &other);
    refused(&kit.send("letter", &wrong), "unapproved-route");
    other["to"] = kit.peer.id.clone();
    other["kind"] = json!("memo");
    let wrong = kit.request(&kit.lead, &kit.lane, &other);
    refused(&kit.send("letter", &wrong), "invalid-request");
}

/// Only the urgent lines and the questions are due: each an addressed ask the carrier posted, one
/// post each. The reports, the reply and the letter wrote notes and left receipts, and no receipt
/// is a turn: no turn in the lead's lane, on the desk or on the pair's route, and nothing wakes
/// the lead.
fn due(kit: &Kit, held: usize) {
    let rooms = [
        (&kit.duty, held),
        (&kit.design, 1),
        (&kit.table, 1),
        (&kit.desk, 0),
        (&kit.pair, 0),
        (&kit.lane, 0),
        (&kit.studio, 0),
    ];
    let mut turns = Vec::new();
    for (scope, count) in rooms {
        assert_eq!(kit.home.asks(scope), count);
        let room = kit.home.turns(scope);
        assert_eq!(room.len(), count);
        turns.extend(room);
    }
    // Each ask wakes the one it addresses; a report, a reply or a letter wakes no one.
    let wakes = [
        (&kit.duty, &kit.peer, true),
        (&kit.design, &kit.designer, true),
        (&kit.table, &kit.peer, true),
        (&kit.desk, &kit.peer, false),
        (&kit.pair, &kit.peer, false),
        (&kit.lane, &kit.lead, false),
    ];
    for (scope, seat, woken) in wakes {
        let wake = kit.home.at(
            &scope["place"],
            "talk.wake.read",
            json!({"room":scope["room"], "lead":seat.id}),
        );
        let line = text(&wake["line"]);
        assert_eq!(line.starts_with("due now"), woken, "{wake}");
        assert!(woken || line == "nothing due", "{wake}");
    }
    assert!(
        turns
            .iter()
            .all(|turn| turn["row"]["author"] == kit.carrier.id)
    );
    let actor = json!({"kind":"Person", "id":kit.carrier.id});
    let page = kit.home.owner(
        "vault.receipts",
        json!({"from":0, "to":u64::MAX, "acts_only":true, "actor":actor}),
    );
    let receipts = page["receipts"].as_array().unwrap();
    let applied = |verb: &str| {
        let ended = |receipt: &&Value| receipt["verb"] == verb && receipt["end"] == "Applied";
        receipts.iter().filter(ended).count()
    };
    assert_eq!(applied("talk.turn.post"), turns.len(), "{page}");
    assert_eq!(applied("notes.create"), 4, "{page}");
    assert_eq!(applied("memory.edit_document"), 2, "{page}");
}

/// A narrower child-place note cannot be framed at the wider world place, a 0o600 profile file
/// with null optional routes and a desk label works, and an explicit private-page `needs` link is
/// preserved verbatim.
fn shared_place_cases(kit: &Kit) {
    let place = kit.home.place.clone();
    for seat in [&kit.lead, &kit.peer, &kit.carrier] {
        kit.home.owner(
            "grant.give_role",
            json!({"holder":{"kind":"Person", "id":seat.id},
                "role":"member", "reach":{"At":place}}),
        );
    }
    let owner_room = kit.home.at(&place, "scope.make_room", Value::Null);
    for seat in [&kit.lead, &kit.carrier] {
        kit.home.at(
            &place,
            "scope.add_to_room",
            json!({"room":owner_room, "who":seat.id, "history":"Full", "role":null}),
        );
    }
    let owner_topic = json!({"place":place, "room":owner_room});
    let shared_desk = kit
        .home
        .scope("shared-desk", &[&kit.carrier, &kit.peer], &[]);
    let shared_duty = kit
        .home
        .scope("shared-duty", &[&kit.carrier, &kit.peer], &[]);
    let profile = json!({
        "source":{"vault":kit.home.status["vault"], "place":owner_topic["place"],
            "room":owner_topic["room"], "lead":kit.lead.id},
        "desk":{"place":shared_desk["place"], "room":shared_desk["room"], "to":"desk"},
        "duty":route(&shared_duty, &kit.peer),
        "pair":null,
        "reply":null
    });
    // A child-place source note (in kit.lane) framed at the wider world place is refused.
    let child_input = json!({"kind":"report", "from":kit.lead.id, "to":"desk", "day":"2026-12-21",
        "action":"Inspect the shared beds", "moved":["Checked hoses"], "quote":null,
        "time":"1h", "next":"Clear weeds", "needs":"oneiron://private/page/custom-ref"});
    let child_note = kit.home.note(&kit.lead, &kit.lane, &child_input);
    let child_frame = kit.frame(&kit.lead.id, &owner_topic, &child_note, &child_input);
    let launch = Launch {
        mode: 0o600,
        ..Launch::new(&kit.carrier, &profile)
    };
    refused(
        &kit.run(launch, "report", &child_frame, &[]),
        "not-authorized",
    );
    // A real note at the wider place succeeds under a 0o600 profile with null unused routes.
    let frame = kit.request(&kit.lead, &owner_topic, &child_input);
    let rep_refs = done(&kit.run(launch, "report", &frame, &[]), 1);
    let view = kit.home.view(&shared_desk, &rep_refs[0]);
    assert!(text(&view["text"]).contains("needs: oneiron://private/page/custom-ref"));
    assert_eq!(kit.home.asks(&shared_desk), 0);
    // A null pair route refuses letters cleanly without affecting other ops.
    let letter_in = json!({"from":kit.lead.id, "to":kit.peer.id, "kind":"letter",
        "text":"Check the north gate"});
    let letter_frame = kit.request(&kit.lead, &owner_topic, &letter_in);
    refused(
        &kit.run(launch, "letter", &letter_frame, &[]),
        "unapproved-route",
    );
    // An urgent line on the distinct duty scope creates due work there alone, never on owner_topic.
    let urgent = kit.request(
        &kit.lead,
        &owner_topic,
        &kit.urgent("INC-SHARED", "Reset the timer"),
    );
    done(&kit.run(launch, "desk", &urgent, &[]), 1);
    assert_eq!(kit.home.asks(&shared_duty), 1);
    assert_eq!(kit.home.asks(&owner_topic), 0);
}

/// A second lead in its own lane gets its own daily report on the shared desk and its own held
/// line for the same incident id, and `kind = "letter"` preserves outward-then-inward order.
fn second_lead_and_letter_cases(kit: &Kit) {
    let peer_lane = kit.home.scope("peer-lane", &[&kit.peer, &kit.carrier], &[]);
    let peer_profile = json!({
        "source":{"vault":kit.home.status["vault"], "place":peer_lane["place"],
            "room":peer_lane["room"], "lead":kit.peer.id},
        "desk":{"place":kit.desk["place"], "room":null, "to":kit.lead.id},
        "duty":route(&kit.duty, &kit.peer),
        "pair":route(&kit.pair, &kit.lead)
    });
    let launch = Launch::new(&kit.carrier, &peer_profile);
    let peer_report = json!({"kind":"report", "from":kit.peer.id, "to":kit.lead.id, "day":DAY,
        "action":"Flush line B before dusk", "moved":["Cleaned filters"], "quote":"Pressure OK",
        "time":"2h", "waits":null, "next":"Check valves", "needs":null});
    let rep_frame = kit.request(&kit.peer, &peer_lane, &peer_report);
    done(&kit.run(launch, "report", &rep_frame, &[]), 1);
    assert_eq!(kit.carried(&kit.desk).len(), 3);
    // Same incident id INC-7 from a distinct lane gets its own held line.
    let peer_urgent = json!({"incident":"INC-7", "revision":1, "from":kit.peer.id,
        "to":kit.peer.id, "kind":"urgent", "need":"Check east pump",
        "until":"2026-12-19T19:00+09:00", "default":"Stay closed", "source_ref":"mail-22"});
    let held_frame = kit.request(&kit.peer, &peer_lane, &peer_urgent);
    done(&kit.run(launch, "desk", &held_frame, &[]), 1);
    assert_eq!(kit.home.asks(&kit.duty), 4);
    // A `kind = "letter"` delivers outward then inward under the peer lead's id.
    let letter_in = json!({"from":kit.peer.id, "to":kit.lead.id, "kind":"letter",
        "text":"Handing over the south keys"});
    let letter_frame = kit.request(&kit.peer, &peer_lane, &letter_in);
    let refs = done(&kit.run(launch, "letter", &letter_frame, &[]), 2);
    let out_view = kit.home.view(&peer_lane, &refs[0]);
    let in_view = kit.home.view(&kit.pair, &refs[1]);
    let expected = format!(
        "Handing over the south keys\nletter from {} to {}",
        text(&kit.peer.id),
        text(&kit.lead.id)
    );
    assert_eq!(text(&out_view["text"]), expected);
    assert_eq!(text(&in_view["text"]), expected);
}

#[test]
fn kit_piece() {
    let mut kit = Kit::start();
    refusals(&kit);
    strangers(&kit);
    reports(&kit);
    let held = holds(&kit);
    let asked = questions(&kit);
    replies(&mut kit, &asked);
    letters(&kit);
    due(&kit, held);
    second_lead_and_letter_cases(&kit);
    shared_place_cases(&kit);
}
