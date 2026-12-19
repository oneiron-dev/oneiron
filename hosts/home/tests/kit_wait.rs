//! A host tick outside the vault, with actual lead notes, task rows and Talk takes.
use core_gate::CallId;
use host_node::door::{self, OwnKey};
use pack_tasks::state::TaskState;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const STATES: [&str; 4] = ["done", "waiting", "refused", "unknown"];

fn rejected(reply: &Value, category: &str) {
    assert_eq!(reply["state"], "refused", "{reply}");
    let (why, detail) = reply["reason"].as_str().unwrap().split_once(": ").unwrap();
    assert_eq!(why, category, "{reply}");
    assert!(!detail.is_empty());
}

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
    room: Value,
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
            room: Value::Null,
        };
        for pack in ["notes", "tasks", "talk"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.owner(
            "notes.kind.register",
            json!({"kind":"plan", "name":"Plan",
            "extraction":"allowed", "level":"vault", "retention":"durable",
            "archive_after_days":null}),
        );
        home.room = home.owner("scope.make_room", Value::Null);
        home
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({"verb":verb, "args":args, "place":self.place,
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
            "grant.give_role",
            json!({"holder":{"kind":"Person", "id":id},
            "role":"member", "reach":{"At":self.place}}),
        );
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
        self.owner(
            "scope.add_to_room",
            json!({"room":self.room, "who":id,
            "history":"Full", "role":null}),
        );
        Seat { id, folder }
    }

    fn card(&self, line: &str) -> Value {
        self.owner(
            "tasks.create",
            json!({"line":line,"role":"Task",
            "brief":{"objective":line,"intent":"print a book","limits":[],"read_first":[],
                     "done_means":["true",""],"ask_when":[]},
            "parent":null,"waits_on":[],"due":null,"type_ref":null,"assignee":null,
            "open_to_take":true,"watch":false,"origin":null,"written_from":[]}),
        )["task"]
            .take()
    }

    fn close(&self, card: &Value) {
        self.owner(
            "tasks.steer",
            json!({"Close":{"task":card, "reason":"proof checked"}}),
        );
    }

    // Only the host proves completion. A readable task in a narrower place
    // must not be included in the boolean map for this place.
    fn input(&self) -> Value {
        let page = self.owner("tasks.list", json!({"live_only":false,"count":32}));
        assert_eq!(page["more"], false);
        let mut cards = json!({});
        for pair in page["tasks"].as_array().unwrap() {
            let task = &pair[1];
            let seen = self.owner("memory.read_row", task["key"].clone());
            if seen["row"]["place"] == self.place {
                let state: TaskState = serde_json::from_value(task["state"].clone()).unwrap();
                cards[task["line"].as_str().unwrap()] = json!(state.is_end());
            }
        }
        json!({"now":self.machine.now() / 1000, "cards":cards})
    }

    fn wake_note(&self, tag: &str, title: &str) {
        self.owner(
            "notes.create",
            json!({"kind":"plan", "title":title, "tags":[tag], "about":[],
            "text":"check the index later", "overrides":{}, "source":"Observed",
            "written_from":[], "origin":null}),
        );
    }
}

/// Writes `config` as a read-only file, the way a host hands the piece its profile.
fn read_only(path: &Path, config: &Value) {
    fs::write(path, config.to_string()).unwrap();
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).unwrap();
}

/// The host's answer to `go` as one line of JSON.
fn line(value: &Value) -> String {
    format!("{value}\n")
}

struct Kit {
    home: Home,
    lead: Seat,
    carrier: Seat,
    file: PathBuf,
    profile: PathBuf,
}

impl Kit {
    fn new() -> Self {
        let home = Home::start();
        let lead = home.enrol("lead");
        let carrier = home.enrol("carrier");
        // The piece follows no link on the approved path: give it one with none.
        let folder = fs::canonicalize(home.machine.folder()).unwrap();
        let file = folder.join("private-path").join("arrival");
        let profile = home.machine.folder().join("profile.json");
        let config = json!({"actor":carrier.id,"files":{"proof":file}});
        read_only(&profile, &config);
        Self {
            home,
            lead,
            carrier,
            file,
            profile,
        }
    }

    fn signed(&self, writer: &Seat, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "place":self.home.place, "args":args});
        let key = OwnKey::open(&writer.folder).unwrap();
        let (mut reply, _) = door::call_as(&self.home.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].take()
    }

    fn plan(&self, writer: &Seat, unit: &str, mut body: Value) -> Value {
        body["unit"] = json!(unit);
        body["room"] = self.home.room.clone();
        body.as_object_mut()
            .unwrap()
            .entry("expires")
            .or_insert(json!(4102444800_u64));
        self.write_plan(writer, &body.to_string())
    }

    fn write_plan(&self, writer: &Seat, text: &str) -> Value {
        let home = &self.home;
        let args = json!({"kind":"plan", "title":"NEXT-WAKE", "tags":["wait"], "about":[],
            "text":text, "overrides":{}, "source":"Observed",
            "written_from":[], "origin":null});
        let note = self.signed(writer, "notes.create", args);
        json!({"vault":home.status["vault"], "place":home.place, "room":home.room,
            "lead":self.lead.id,
            "source":note["note"],"revision":note["pin"],"phase":"tick","settings":{},
            "input":home.input()})
    }

    fn piece(&self, frame: &Value, grant: impl FnOnce() -> String) -> Value {
        self.launch(&["tick"], frame, |_, _| {}, grant)
    }

    /// Runs the piece as a host does. `adjust` may change the launch or the frame's bytes;
    /// `grant` gives the host's answer to `go` exactly as it is written.
    fn launch(
        &self,
        ops: &[&str],
        frame: &Value,
        adjust: impl FnOnce(&mut Command, &mut Vec<u8>),
        grant: impl FnOnce() -> String,
    ) -> Value {
        // Give the child a two-way descriptor at fd 2; stdout is the reply alone.
        let (peer, child) = UnixStream::pair().unwrap();
        let mut command = Command::new("python3");
        command
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "tools/house/kit/wait.py"])
            .args(ops)
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.home.program)
            .env("ONEIRON_DOOR", &self.home.seats)
            .env("ONEIRON_AS", &self.carrier.folder)
            .env("ONEIRON_KIT_PROFILE", &self.profile)
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)));
        let mut input = serde_json::to_vec(frame).unwrap();
        adjust(&mut command, &mut input);
        let mut process = command.spawn().unwrap();
        // The command keeps the child's end: let it go, so that a child that
        // ends without asking leaves the host's end at its end of file.
        drop(command);
        process.stdin.take().unwrap().write_all(&input).unwrap();
        let mut control = BufReader::new(peer);
        let mut line = String::new();
        control.read_line(&mut line).unwrap();
        if !line.is_empty() {
            assert_eq!(line, format!("go {}\n", frame["source"].as_str().unwrap()));
            // A bare stop, the revision as JSON with or without its newline,
            // or nothing at all before the host hangs up.
            // The host owns wake controls. The kit seat needs no power to
            // take or even read a wake. A resume cannot release an old tick.
            let before = self.wake("talk.wake.read");
            let proposed = grant();
            let after = self.wake("talk.wake.read");
            let answer = if before["line"] == "paused" || after["line"] == "paused" {
                "stop".to_owned()
            } else if before["clock"]["stop_revision"] != after["clock"]["stop_revision"] {
                "null\n".to_owned()
            } else {
                proposed
            };
            control.get_mut().write_all(answer.as_bytes()).unwrap();
            if answer.is_empty() {
                control.get_mut().shutdown(Shutdown::Write).unwrap();
            }
        }
        // As a host does, keep the control socket open until the child exits.
        let output = process.wait_with_output().unwrap();
        drop(control);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let Some((first, "")) = text.split_once('\n') else {
            panic!("not one line of JSON: {text:?}")
        };
        let reply: Value = serde_json::from_str(first).unwrap();
        assert_eq!(reply.as_object().unwrap().len(), 3);
        assert!(reply["reason"].is_string());
        assert!(
            STATES.contains(&reply["state"].as_str().unwrap()),
            "{reply}"
        );
        assert!(reply["refs"].is_array());
        if reply["state"] == "done" {
            assert!(!line.is_empty());
            assert_eq!(reply["refs"].as_array().unwrap().len(), 1);
        } else {
            assert_eq!(reply["refs"], json!([]));
        }
        assert!(!reply.to_string().contains("private-path"));
        reply
    }

    /// The piece refuses this launch or frame before it asks the host anything.
    fn refused(
        &self,
        ops: &[&str],
        frame: &Value,
        adjust: impl FnOnce(&mut Command, &mut Vec<u8>),
    ) {
        let reply = self.launch(ops, frame, adjust, no_release);
        rejected(&reply, "unavailable");
    }

    /// A read-only copy of the profile beside it, changed.
    fn profile_copy(&self, name: &str, change: impl FnOnce(&mut Value)) -> PathBuf {
        let mut config: Value = serde_json::from_slice(&fs::read(&self.profile).unwrap()).unwrap();
        change(&mut config);
        let path = self.profile.with_file_name(name);
        read_only(&path, &config);
        path
    }

    fn tick(&self, frame: &Value, state: &str) -> Value {
        let mut frame = frame.clone();
        frame["input"] = self.home.input();
        let reply = self.piece(&frame, || line(&frame["revision"]));
        assert_eq!(reply["state"], state, "{reply}");
        reply
    }

    fn rejected_tick(&self, frame: &Value, category: &str) -> Value {
        let reply = self.tick(frame, "refused");
        rejected(&reply, category);
        reply
    }

    fn wake(&self, verb: &str) -> Value {
        self.home
            .owner(verb, json!({"room":self.home.room, "lead":self.lead.id}))
    }

    fn turns(&self) -> Value {
        self.home
            .owner("talk.read.room", json!({"room":self.home.room}))["turns"]
            .take()
    }

    fn check_call(&self, turn: &Value) {
        let text: String = turn["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        let name = text.lines().last().unwrap();
        let call = json!(CallId::of(&[name.as_bytes()]));
        let page = self.home.owner(
            "vault.receipts",
            json!({"from":0,"to":u64::MAX,"acts_only":true,
                "actor":{"kind":"Person","id":self.carrier.id}}),
        );
        let matching: Vec<_> = page["receipts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["call"] == call)
            .collect();
        assert_eq!(matching.len(), 1, "{page}");
        assert_eq!(matching[0]["verb"], "talk.turn.post");
        assert_eq!(matching[0]["end"], "Applied");
    }

    fn assert_return(&self, frame: &Value, why: &str) -> Value {
        let reply = self.tick(frame, "done");
        assert_eq!(reply["reason"], why);
        assert_eq!(reply["refs"].as_array().unwrap().len(), 1);
        let turns = self.turns();
        let last = turns.as_array().unwrap().last().unwrap();
        assert_eq!(last["turn"], reply["refs"][0]);
        assert_eq!(last["row"]["author"], self.carrier.id);
        assert_eq!(last["row"]["room"], frame["room"]);
        assert_eq!(last["end"], "Complete");
        assert_eq!(last["row"]["addressed_to"], json!([self.lead.id]));
        assert!(last["messages"][0]["text"].as_str().unwrap().contains(why));
        let text: String = last["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            text.lines().last().unwrap(),
            format!("NEXT-WAKE {}", frame["source"].as_str().unwrap())
        );
        assert!(!turns.to_string().contains("private-path"));
        // A retry answers exactly as the return did and posts nothing.
        assert_eq!(self.tick(frame, "done"), reply);
        assert_eq!(self.turns(), turns);
        self.check_call(last);
        reply
    }
}

fn owner_opening(kit: &Kit, plan: &Value) {
    let home = &kit.home;
    kit.signed(
        &kit.lead,
        "notes.create",
        json!({"kind":"plan", "title":"wake not before 4102444800", "tags":["wake"], "about":[],
        "text":"the next wake's reason: check the index later", "overrides":{}, "source":"Observed",
        "written_from":[], "origin":null}),
    );
    let future = kit.wake("talk.wake.read")["line"].clone();
    assert_eq!(future, "not before 4102444800: check the index later");
    home.owner(
        "talk.turn.post",
        json!({"placing":{"room":home.room,"thread":null,"head":null,
        "answers":null,"addressed":[{"Person":kit.lead.id}],"once_for":null,"continues":null,
        "regenerates":null,"started_session":null},
        "parts":[{"text":"both cards ended","quote":null}],
        "end":"Complete"}),
    );
    let takes = kit.wake("talk.wake.read")["takes"].as_u64().unwrap();
    kit.tick(plan, "waiting");
    assert_eq!(kit.wake("talk.wake.read")["takes"], takes);
    assert_eq!(kit.wake("talk.wake.take")["taken"], true);
    assert_eq!(kit.wake("talk.wake.read")["line"], future);
}

fn no_release() -> String {
    panic!("this tick has no result to post")
}

/// Only the wire's own launch is served: exactly its five names, an absolute program, a read-only
/// profile bound to the actor and a control socket. Anything else is refused before a `go`.
fn check_launch(kit: &Kit, plan: &Value) {
    let before = kit.turns();
    let tick: &[&str] = &["tick"];
    kit.refused(tick, plan, |c, _| {
        c.env("PATH", "/usr/bin:/bin");
    });
    kit.refused(tick, plan, |c, _| {
        c.env("LC_CTYPE", "en_US.UTF-8");
    });
    kit.refused(tick, plan, |c, _| {
        c.env_remove("ONEIRON_DOOR");
    });
    kit.refused(tick, plan, |c, _| {
        c.env("ONEIRON_PROGRAM", "oneiron");
    });
    kit.refused(tick, plan, |c, _| {
        c.env("ONEIRON_KIT_PROFILE", "profile.json");
    });
    kit.refused(tick, plan, |c, _| {
        c.env("ONEIRON_CONTROL_FD", "two");
    });
    // The request is current, but standard input is no socket to ask on.
    kit.refused(tick, plan, |c, _| {
        c.env("ONEIRON_CONTROL_FD", "0");
    });
    let writable = kit.profile.with_file_name("writable.json");
    fs::write(&writable, fs::read(&kit.profile).unwrap()).unwrap();
    let linked = kit.profile.with_file_name("linked.json");
    std::os::unix::fs::symlink(&kit.profile, &linked).unwrap();
    let elsewhere = kit.profile_copy("elsewhere.json", |p| p["room"] = kit.lead.id.clone());
    let as_lead = kit.profile_copy("as-lead.json", |p| p["actor"] = kit.lead.id.clone());
    for profile in [writable, linked, elsewhere, as_lead] {
        kit.refused(tick, plan, |c, _| {
            c.env("ONEIRON_KIT_PROFILE", &profile);
        });
    }
    assert_eq!(kit.turns(), before);
}

fn check_frame(kit: &Kit, plan: &Value) {
    let before = kit.turns();
    let ops: [&[&str]; 5] = [&["post"], &[""], &["TICK"], &[], &["tick", "tick"]];
    for op in ops {
        kit.refused(op, plan, |_, _| {});
    }
    for (field, value) in [
        ("phase", json!("read")),
        ("vault", kit.home.room.clone()),
        ("place", Value::Null),
        ("lead", kit.carrier.id.clone()),
        ("room", kit.lead.id.clone()),
        ("extra", json!(true)),
        ("source", json!("x")),
        ("revision", Value::Null),
        ("revision", json!([plan["revision"]])),
        ("settings", json!([])),
        ("settings", json!({"path":kit.file})),
        ("input", json!({"cards":{},"now":0,"path":kit.file})),
        ("input", json!({"cards":{"../press":true},"now":0})),
        ("input", json!({"unit":"press","now":0})),
        ("input", json!({"cards":{}})),
        ("input", json!({"cards":{},"now":false})),
        ("input", json!({"cards":{},"now":-1})),
        ("input", json!({"cards":{},"now":1.5})),
        ("input", json!({"cards":{"cover":1,"pages":true},"now":1})),
        (
            "input",
            json!({"cards":{"cover":true,"pages":"false"},"now":1}),
        ),
        ("input", json!({"cards":["cover","pages"],"now":1})),
    ] {
        let mut invalid = plan.clone();
        invalid[field] = value;
        rejected(&kit.piece(&invalid, no_release), "unavailable");
    }
    let mut absent = plan.clone();
    absent.as_object_mut().unwrap().remove("settings");
    rejected(&kit.piece(&absent, no_release), "unavailable");
    // Bytes that no encoder of a frame writes: not JSON, no object, a field
    // given twice, a number JSON does not have, a moment past any clock's.
    let text = plan.to_string();
    let now = format!("\"now\":{}", plan["input"]["now"]);
    assert!(text.contains(&now));
    for bytes in [
        "not JSON".to_owned(),
        "[]".to_owned(),
        format!("{{\"phase\":\"tick\",{}", &text[1..]),
        text.replace(&now, "\"now\":NaN"),
        text.replace(&now, "\"now\":18446744073709551616"),
    ] {
        kit.refused(&["tick"], plan, |_, input| *input = bytes.into_bytes());
    }
    for field in ["source", "revision"] {
        let mut stale = plan.clone();
        stale[field] = kit.home.room.clone();
        rejected(&kit.piece(&stale, no_release), "stale");
    }
    assert_eq!(kit.turns(), before);
}

fn check_cards(kit: &Kit, a: &Value, b: &Value) {
    kit.home.close(b);
    let plan = kit.plan(&kit.lead, "bind", json!({"cards":["cover","pages"]}));
    check_frame(kit, &plan);
    // Both cards have ended, but only the host's own revision releases that.
    let denied = kit.piece(&plan, || "stop".into());
    assert_eq!(
        denied,
        json!({"state":"waiting","refs":[],"reason":"stopped by host"})
    );
    let hung_up = kit.piece(&plan, String::new);
    assert_eq!(
        hung_up,
        json!({"state":"waiting","refs":[],"reason":"host did not confirm revision"})
    );
    let stale = kit.piece(&plan, || "null\n".into());
    rejected(&stale, "stale");
    let wrong_pin = kit.piece(&plan, || line(&kit.home.room));
    rejected(&wrong_pin, "stale");
    let malformed = kit.piece(&plan, || format!("{} true\n", plan["revision"]));
    rejected(&malformed, "unavailable");
    // One matching line must not authorize another answer or outrun a stop.
    let twice = kit.piece(&plan, || line(&plan["revision"]).repeat(2));
    rejected(&twice, "unavailable");
    let cancelled = kit.piece(&plan, || line(&plan["revision"]) + "stop");
    assert_eq!(cancelled, denied);
    let incomplete = kit.piece(&plan, || "\"unfinished".into());
    rejected(&incomplete, "unavailable");
    assert_eq!(incomplete["reason"], "unavailable: control timed out");
    let cancelled = kit.piece(&plan, || {
        kit.home.owner(
            "tasks.steer",
            json!({"Reopen":{"task":a,"left":"more corrections"}}),
        );
        assert_ne!(plan["input"], kit.home.input());
        "stop".into()
    });
    assert_eq!(cancelled, denied);
    let reopened = kit.tick(&plan, "waiting");
    assert_eq!(reopened["reason"], "1 of 2 cards ended");
    // A bare revision on a socket the host keeps open is as good as a line.
    let mut fresh = plan.clone();
    fresh["input"] = kit.home.input();
    assert_eq!(kit.piece(&fresh, || plan["revision"].to_string()), reopened);
    // Withdrawn by its lead, the request is no longer current; restored, it waits again.
    let note = json!({"note":plan["source"]});
    kit.signed(&kit.lead, "notes.archive", note.clone());
    assert_eq!(
        kit.rejected_tick(&plan, "stale")["reason"],
        "stale: source not current"
    );
    kit.signed(&kit.lead, "notes.restore", note);
    assert_eq!(kit.tick(&plan, "waiting"), reopened);
    assert_eq!(kit.turns().as_array().unwrap().len(), 1);
    kit.home.close(a);
    kit.assert_return(&plan, "all cards ended");
}

fn file_approval(kit: &Kit, file: &Value) {
    let before = kit.turns();
    let parent = kit.file.parent().unwrap();
    std::os::unix::fs::symlink(kit.home.machine.folder(), parent).unwrap();
    kit.rejected_tick(file, "unavailable");
    fs::remove_file(parent).unwrap();
    fs::create_dir_all(&kit.file).unwrap();
    kit.rejected_tick(file, "unavailable");
    fs::remove_dir(&kit.file).unwrap();
    std::os::unix::fs::symlink(&kit.profile, &kit.file).unwrap();
    kit.rejected_tick(file, "unavailable");
    fs::remove_file(&kit.file).unwrap();
    // Opening a FIFO would block; the piece looks at it and does not open it.
    let fifo = output_of(Command::new("mkfifo").arg(&kit.file));
    assert!(fifo.status.success(), "{fifo:?}");
    kit.rejected_tick(file, "unavailable");
    fs::remove_file(&kit.file).unwrap();
    fs::write(&kit.file, "private-path").unwrap();
    let vanished = kit.piece(file, || {
        fs::remove_file(&kit.file).unwrap();
        line(&file["revision"])
    });
    assert_eq!(vanished["state"], "waiting");
    assert_eq!(vanished["reason"], "file not yet present");
    fs::write(&kit.file, "private-path").unwrap();
    // A profile that anyone may rewrite approves nothing.
    let saved = kit.profile.with_extension("saved");
    let writable = kit.piece(file, || {
        fs::rename(&kit.profile, &saved).unwrap();
        fs::write(&kit.profile, fs::read(&saved).unwrap()).unwrap();
        line(&file["revision"])
    });
    rejected(&writable, "unavailable");
    rejected(&kit.piece(file, no_release), "unavailable");
    fs::rename(&saved, &kit.profile).unwrap();
    // An approval withdrawn while the host decides leaves nothing to release.
    let withdrawn = kit.piece(file, || {
        fs::rename(&kit.profile, &saved).unwrap();
        let mut config: Value = serde_json::from_slice(&fs::read(&saved).unwrap()).unwrap();
        config["files"] = json!({});
        read_only(&kit.profile, &config);
        line(&file["revision"])
    });
    rejected(&withdrawn, "stale");
    rejected(&kit.piece(file, no_release), "unavailable");
    fs::rename(&saved, &kit.profile).unwrap();
    assert_eq!(kit.turns(), before);
}

// A resume restores the lead, not permission for a tick from before the stop.
fn changed_control(kit: &Kit, file: &Value) {
    let world = kit.home.place["world"].as_str().unwrap();
    kit.home.owner(
        "setting.set",
        json!({"key":"talk.wake.clock", "place":"Vault", "value":{"Map":{(world):{"Map":{
            "gap_s":{"Int":73}, "per_hour":{"Int":9}, "deadline_s":{"Int":4181}
        }}}}}),
    );
    let before = kit.turns();
    let first = kit.wake("talk.wake.read")["clock"]["stop_revision"].clone();
    assert!(first.is_string());
    let stale = kit.piece(file, || {
        kit.home.wake_note("wake-pause", "paused");
        kit.home.wake_note("wake-pause", "resumed");
        line(&file["revision"])
    });
    assert_ne!(kit.wake("talk.wake.read")["clock"]["stop_revision"], first);
    rejected(&stale, "stale");
    assert_eq!(kit.turns(), before);
}

fn check_file(kit: &mut Kit, old: &Value) {
    let mut file = Value::Null;
    let replaced = kit.piece(old, || {
        file = kit.plan(&kit.lead, "press", json!({"file":"proof"}));
        line(&old["revision"])
    });
    rejected(&replaced, "replaced");
    kit.rejected_tick(old, "replaced");
    let forged = kit.plan(&kit.carrier, "press", json!({"file":"proof"}));
    kit.rejected_tick(&forged, "unavailable");
    let invalid = kit.plan(&kit.lead, "press", json!({"file":kit.profile}));
    kit.rejected_tick(&invalid, "unavailable");
    let missing = kit.plan(&kit.lead, "press", json!({"cards":[kit.home.room]}));
    kit.rejected_tick(&missing, "unavailable");
    assert_eq!(kit.tick(&file, "waiting")["reason"], "file not yet present");
    file_approval(kit, &file);
    let before = kit.turns();
    let paused = kit.piece(&file, || {
        kit.home.wake_note("wake-pause", "paused");
        line(&file["revision"])
    });
    // The file is there, yet a paused lead holds the return back, as a wait.
    let held = json!({"state":"waiting","refs":[],"reason":"stopped by host"});
    assert_eq!(paused, held);
    assert_eq!(kit.tick(&file, "waiting"), held);
    kit.home.reopen();
    assert_eq!(kit.tick(&file, "waiting"), held);
    assert_eq!(kit.turns(), before);
    kit.home.wake_note("wake-pause", "resumed");
    changed_control(kit, &file);
    let mut by_pin = file.clone();
    by_pin["input"]["cards"] = json!({});
    let returned = kit.assert_return(&file, "file arrived");
    assert_eq!(kit.piece(&by_pin, || line(&file["revision"])), returned);
    fs::remove_file(&kit.file).unwrap();
    let posted = kit.turns();
    kit.home.reopen();
    let stopped = kit.piece(&file, || "stop".into());
    assert_eq!(stopped["reason"], "stopped by host");
    // Reopened, and with the file gone again, a retry still answers as the return did.
    assert_eq!(kit.tick(&file, "done"), returned);
    assert_eq!(kit.turns(), posted);
}

fn retry_after_echo(kit: &Kit, plan: &Value, returned: &Value) {
    let turns = kit.turns();
    let original = turns.as_array().unwrap().last().unwrap();
    assert_eq!(original["turn"], returned["refs"][0]);
    let text = &original["messages"][0]["text"];
    kit.signed(
        &kit.carrier,
        "talk.turn.post",
        json!({"placing":{"room":kit.home.room,"thread":null,"head":original["turn"],
        "answers":null,"addressed":[],"once_for":null,"continues":null,
        "regenerates":null,"started_session":null},
        "parts":[{"text":text,"quote":null}],"end":"Complete"}),
    );
    let after_echo = kit.turns();
    assert_eq!(kit.tick(plan, "done"), *returned);
    assert_eq!(kit.turns(), after_echo);
}

fn check_revisions(kit: &Kit, card: &str) {
    let mut plan = kit.plan(&kit.lead, "edit", json!({"cards":[card]}));
    let before = kit.turns();
    let edit = json!({"entity":plan["source"], "offset":0, "remove":0,
        "insert":" ", "source":"Observed", "written_from":[]});
    let mut pin = Value::Null;
    let stale = kit.piece(&plan, || {
        pin = kit.signed(&kit.lead, "memory.edit_document", edit.clone())["pin"].take();
        line(&plan["revision"])
    });
    rejected(&stale, "stale");
    assert_ne!(pin, plan["revision"]);
    kit.rejected_tick(&plan, "stale");
    assert_eq!(kit.turns(), before);
    plan["revision"] = pin;
    kit.assert_return(&plan, "all cards ended");
    plan["revision"] = kit.home.owner("memory.edit_document", edit)["pin"].take();
    rejected(&kit.piece(&plan, no_release), "unavailable");
}

fn narrower_card(kit: &mut Kit) {
    let place = kit.home.place.clone();
    kit.home.place["facet"] = json!({"One":kit.home.room});
    let card = kit.home.card("ended in a narrower facet");
    kit.home.close(&card);
    kit.home.place = place;
    let visible = kit.signed(&kit.carrier, "tasks.get", json!({"task":card}));
    assert_eq!(visible["state"], "Done");
    let plan = kit.plan(
        &kit.lead,
        "press",
        json!({"cards":["ended in a narrower facet"], "at_most":0}),
    );
    assert!(
        plan["input"]["cards"]
            .get("ended in a narrower facet")
            .is_none()
    );
    let before = kit.turns();
    rejected(&kit.piece(&plan, no_release), "unavailable");
    assert_eq!(kit.turns(), before);
}

fn invalid_replacements(kit: &Kit, card: &str) {
    let open = "not yet ended";
    kit.home.card(open);
    let valid = kit.plan(
        &kit.lead,
        "press",
        json!({"cards":[card,open], "at_most":0}),
    );
    let before = kit.turns();
    for request in [
        json!({"file":"unapproved"}),
        json!({"file":"proof", "path":kit.file}),
        json!({"file":"proof", "cards":[card]}),
        json!({"cards":[]}),
        json!({"cards":[card,card]}),
        json!({"cards":[card,kit.home.room], "at_most":0}),
        json!({"cards":[card], "expires":-1}),
        json!({"cards":[card], "expires":false}),
        json!({"cards":[card], "expires":2000.5}),
        json!({"cards":[card], "at_most":-1}),
        json!({"cards":[card], "at_most":true}),
        json!({"cards":[card], "at_most":2000.5}),
    ] {
        let bad = kit.plan(&kit.lead, "press", request);
        rejected(&kit.piece(&bad, no_release), "unavailable");
    }
    let room = &kit.home.room;
    let duplicate =
        format!(r#"{{"room":{room},"unit":"other","unit":"press","file":"proof","expires":3000}}"#);
    let wrong_room = json!({"room":kit.lead.id,"unit":"press","file":"proof","expires":3000});
    let file = r#""unit":"press","file":"proof","expires":3000"#;
    for text in [
        duplicate,
        wrong_room.to_string(),
        "not JSON: proof arrived".into(),
        format!(r#"{{"room":{room},"unit":"press","file":"proof"}}"#),
        format!(r#"{{"room":{room},{file},"at_most":18446744073709551616}}"#),
        format!(r#"{{"room":{room},{file},"at_most":NaN}}"#),
    ] {
        let bad = kit.write_plan(&kit.lead, &text);
        rejected(&kit.piece(&bad, no_release), "unavailable");
    }
    let other = kit.plan(&kit.lead, "other", json!({"file":"unapproved"}));
    rejected(&kit.piece(&other, no_release), "unavailable");
    // Expiry is not a timeout result, even for a finished card or a due at-most.
    let expired = kit.plan(
        &kit.lead,
        "expired",
        json!({"cards":[card], "expires":2000, "at_most":2000}),
    );
    assert_eq!(
        kit.rejected_tick(&expired, "stale")["reason"],
        "stale: request expired"
    );
    // The last moment is still a moment: so far an at-most leaves its unit waiting.
    let far = kit.plan(
        &kit.lead,
        "far",
        json!({"cards":[open], "at_most":u64::MAX}),
    );
    assert_eq!(kit.tick(&far, "waiting")["reason"], "0 of 1 cards ended");
    assert_eq!(kit.turns(), before);
    kit.assert_return(&valid, "at-most reached");
}

fn revoked_during_go(kit: &Kit, card: &str) {
    let plan = kit.plan(&kit.lead, "final", json!({"cards":[card]}));
    let before = kit.turns();
    let reply = kit.piece(&plan, || {
        let grants = kit.home.owner("grant.show", Value::Null);
        for pair in grants["grants"].as_array().unwrap() {
            if pair[0]["holder"]["id"] == kit.carrier.id {
                kit.home
                    .owner("grant.take_back", json!({"grant":pair[0]["id"]}));
            }
        }
        line(&plan["revision"])
    });
    rejected(&reply, "unavailable");
    rejected(&kit.piece(&plan, no_release), "unavailable");
    assert_eq!(kit.turns(), before);
}

#[test]
fn kit_piece() {
    let mut kit = Kit::new();
    let a = kit.home.card("cover");
    let b = kit.home.card("pages");
    kit.home.close(&a);
    let old = kit.plan(&kit.lead, "press", json!({"cards":["cover","pages"]}));
    let stopped = kit.piece(&old, || "stop".into());
    assert_eq!(
        stopped,
        json!({"state":"waiting","refs":[],"reason":"stopped by host"})
    );
    rejected(&kit.piece(&old, || "null\n".into()), "stale");
    assert_eq!(kit.tick(&old, "waiting")["reason"], "1 of 2 cards ended");
    check_launch(&kit, &old);
    owner_opening(&kit, &old);
    kit.tick(&old, "waiting");
    check_cards(&kit, &a, &b);
    check_file(&mut kit, &old);
    let expiry = kit.plan(&kit.lead, "press", json!({"file":"proof", "at_most":2000}));
    kit.home.machine.at(1_999_999);
    assert_eq!(
        kit.tick(&expiry, "waiting")["reason"],
        "file not yet present"
    );
    kit.home.machine.at(2_000_000);
    let returned = kit.assert_return(&expiry, "at-most reached");
    assert_eq!(kit.turns().as_array().unwrap().len(), 4);
    assert_eq!(kit.wake("talk.wake.take")["taken"], true);
    assert_eq!(
        kit.wake("talk.wake.read")["line"],
        "not before 4102444800: check the index later"
    );
    retry_after_echo(&kit, &expiry, &returned);
    kit.home.owner(
        "setting.set",
        json!({"key":"talk.message.split_at", "place":"Vault", "value":{"Int":48}}),
    );
    check_revisions(&kit, "cover");
    let turns = kit.turns();
    let split = turns.as_array().unwrap().last().unwrap();
    assert!(split["messages"].as_array().unwrap().len() > 1);
    narrower_card(&mut kit);
    invalid_replacements(&kit, "cover");
    revoked_during_go(&kit, "cover");
}

#[test]
fn replaced_wait_stays_replaced_after_replacement_expires() {
    let kit = Kit::new();
    let cover = kit.home.card("cover");
    kit.home.close(&cover);
    let n1 = kit.plan(
        &kit.lead,
        "press",
        json!({"cards":["cover"], "expires":5000}),
    );
    std::thread::sleep(Duration::from_millis(5));
    let n2 = kit.plan(&kit.lead, "press", json!({"file":"proof", "expires":2000}));
    let before = kit.turns();
    assert_eq!(before.as_array().unwrap().len(), 0);
    kit.home.machine.at(1_500_000);
    assert_eq!(
        kit.rejected_tick(&n1, "replaced")["reason"],
        "replaced: newer NEXT-WAKE for this unit"
    );
    assert_eq!(kit.turns(), before);
    kit.home.machine.at(2_000_000);
    assert_eq!(
        kit.rejected_tick(&n2, "stale")["reason"],
        "stale: request expired"
    );
    assert_eq!(
        kit.rejected_tick(&n1, "replaced")["reason"],
        "replaced: newer NEXT-WAKE for this unit"
    );
    assert_eq!(kit.turns(), before);
}
