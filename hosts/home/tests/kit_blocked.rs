//! Drive tools/house/kit/blocked.py through its frozen wire interface alone, as the Lead seat,
//! with a fake clock: what it may be judged by is the task state Tasks reads, the held lines Nyx
//! can see in the private place, the answer's state and the control fd, never its own records.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_tasks::forms::CreateArgs;
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const HOUR: u64 = 3_600_000;

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

fn enrol(v: &mut Vault, label: &str, place: Place) -> Value {
    let invite = people::InviteArgs {
        kind: PersonKind::Agent,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    let person = invited.person;
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    let vault = v.host().gate().open_report().unwrap().vault;
    let key = OwnKey::make(&v.machine.folder().join(label)).unwrap();
    let answer = v.owner_answer(people::ENROL_KEY, &key.enrol_args(vault, person), place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    json!(person)
}

struct Kit {
    machine: Machine,
    socket: PathBuf,
    seats: PathBuf,
    place: Place,
    vault: Value,
    lead: Value,
    nyx: Value,
    room: Value,
}

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

impl Kit {
    fn new() -> Self {
        let place = Place::whole_world(Id::of(Purpose::new("kit.test"), &[b"private"]));
        let mut v = Vault::open(build());
        v.install(&pack_notes::declaration());
        v.install(&pack_tasks::declaration());
        v.install(&pack_talk::declaration());
        let lead = enrol(&mut v, "Lead", place);
        let nyx = enrol(&mut v, "Nyx", place);
        let vault = json!(v.host().gate().open_report().unwrap().vault);
        v.close();
        let at = v.machine.folder();
        let profile = at.join("profile");
        fs::write(&profile, json!({"to":nyx}).to_string()).unwrap();
        let mut mode = fs::metadata(&profile).unwrap().permissions();
        mode.set_readonly(true);
        fs::set_permissions(profile, mode).unwrap();
        Self {
            socket: at.join("door"),
            seats: at.join("seats"),
            machine: v.machine,
            place,
            vault,
            lead,
            nyx,
            room: Value::Null,
        }
    }

    fn serve<T>(&mut self, test: impl FnOnce(&Kit) -> T) -> T {
        thread::scope(|scope| {
            let mut opening = self.machine.opening();
            let packs = build();
            opening.compiled = packs.compiled;
            opening.bodies = packs.bodies;
            opening.forms = vec![pack_notes::forms, pack_tasks::forms, pack_talk::forms];
            let server = scope.spawn(|| {
                proofs_host::open(opening)
                    .serve_with_seats(&self.socket, Some(&self.seats))
                    .unwrap();
            });
            let start = Instant::now();
            while UnixStream::connect(&self.seats).is_err() {
                assert!(!server.is_finished() && start.elapsed() < Duration::from_secs(20));
                thread::yield_now();
            }
            let _stop = Stop(&self.socket);
            if self.room.is_null() {
                self.room = self.call("Owner", "scope.make_room", Value::Null);
                let status = door::ask(&self.socket, "status", &json!({})).unwrap();
                for who in [&self.lead, &self.nyx] {
                    self.call(
                        "Owner",
                        "machine.name_agent",
                        json!({"agent":who,
                        "machine":status["result"]["machine"],"moved_from":null}),
                    );
                    self.call(
                        "Owner",
                        "scope.add_to_room",
                        json!({"room":self.room,
                        "who":who,"history":"Full","role":null}),
                    );
                }
            }
            test(self)
        })
    }

    fn call(&self, who: &str, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let mut reply = if who == "Owner" {
            door::ask(&self.socket, "call", &params).unwrap()
        } else {
            let key = OwnKey::open(&self.machine.folder().join(who)).unwrap();
            door::call_as(&self.seats, &key, &params.to_string())
                .unwrap()
                .0
        };
        assert_eq!(reply["result"]["answer"], "done", "{who} {verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn task(&self, line: &str, take: bool) -> Value {
        let mut args = CreateArgs::line(line);
        args.open_to_take = Some(true);
        let id = self.call("Lead", "tasks.create", json!(args))["task"].take();
        if take {
            self.call("Lead", "tasks.take", json!({"task":id}));
        }
        id
    }

    fn state(&self, task: &Value) -> Value {
        self.call("Lead", "tasks.get", json!({"task":task}))["state"].take()
    }

    // One Lead request note per frame: its JSON text is the input, the frame names its pin.
    fn frame(&self, task: &Value, mut input: Value) -> Value {
        self.machine.later(1);
        input["now"] = json!(self.machine.now());
        input["task"] = task.clone();
        let phase = match input["op"].as_str().unwrap() {
            op @ ("after" | "tick") => op,
            _ => "request",
        };
        let source = self.call(
            "Lead",
            "notes.create",
            json!({
                "kind":"observation","title":"Lead request","text":input.to_string(),
                "tags":[],"about":[],"source":"Generated","written_from":[],"origin":null,
                "overrides":{"level":"writer_only","retention":null,
                    "archive_after_days":null,"extraction":null}
            }),
        );
        assert!(!source["pin"].is_null());
        json!({"vault":self.vault,"place":self.place,"room":self.room,"lead":self.lead,
            "phase":phase,"source":source["note"],"revision":source["pin"],"input":input,
            "settings":{"desk":{
                "enabled":true,"block_minutes":3,"block_turns":2,"repeat_hours":1
            }}
        })
    }

    fn observations(&self) -> usize {
        let notes = self.call("Lead", "notes.list", json!({"kind":"observation"}));
        notes
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["writer"] == self.lead)
            .count()
    }

    fn disposition(&self, frame: &Value) -> Value {
        let args = json!({"task":frame["input"]["task"]});
        let task = self.call("Lead", "tasks.get", args);
        json!([task["state"], task["blocked_on"]])
    }

    // Each frame starts a fresh interpreter with the five launch variables alone. Its control
    // fd is a duplex socket at fd 2. The peer answers every `go <source>` with the revision,
    // up to `permits` of them, then sends `denial` and closes its side.
    fn invoke(&self, frame: &Value, permits: usize, denial: &str) -> (Value, usize) {
        let before = self.observations();
        let previous = self.disposition(frame);
        let (parent, child) = UnixStream::pair().unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let linked =
            std::env::var_os("M1_PROGRAM").unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let mut program = Command::new("python3")
            .env_clear()
            .env("ONEIRON_PROGRAM", linked)
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", self.machine.folder().join("Lead"))
            .env("ONEIRON_KIT_PROFILE", self.machine.folder().join("profile"))
            .env("ONEIRON_CONTROL_FD", "2")
            .current_dir(root)
            .args([
                "-I",
                "tools/house/kit/blocked.py",
                frame["input"]["op"].as_str().unwrap(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)))
            .spawn()
            .unwrap();
        writeln!(program.stdin.take().unwrap(), "{frame}").unwrap();
        let mut control = BufReader::new(parent);
        let mut count = 0;
        let mut line = String::new();
        while control.read_line(&mut line).unwrap() != 0 {
            assert_eq!(line, format!("go {}\n", frame["source"].as_str().unwrap()));
            line.clear();
            count += 1;
            if count > permits {
                control.get_mut().write_all(denial.as_bytes()).unwrap();
                control
                    .get_mut()
                    .shutdown(std::net::Shutdown::Write)
                    .unwrap();
            } else {
                writeln!(control.get_mut(), "{}", frame["revision"]).unwrap();
            }
        }
        let out = program.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let reply: Value =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"));
        let states = ["done", "waiting", "refused", "unknown"];
        assert!(
            states.contains(&reply["state"].as_str().unwrap_or("")),
            "{reply}"
        );
        assert!(
            reply["refs"].is_array() && reply["reason"].is_string(),
            "{reply}"
        );
        let changed = self.disposition(frame) != previous;
        if changed {
            assert!(matches!(
                frame["input"]["op"].as_str(),
                Some("block" | "unblock")
            ));
        }
        let writes = self.observations() - before + usize::from(changed);
        assert_eq!(count.min(permits), writes, "{}: {reply}", frame["input"]);
        (reply, count)
    }

    fn done(&self, frame: &Value) -> Value {
        let (reply, _) = self.invoke(frame, usize::MAX, "");
        assert_eq!(reply["state"], "done", "{}: {reply}", frame["input"]);
        reply
    }

    fn expect_writes(&self, frame: &Value, writes: usize) {
        let (reply, granted) = self.invoke(frame, usize::MAX, "");
        assert_eq!(reply["state"], "done", "{}: {reply}", frame["input"]);
        assert_eq!(granted, writes, "{}: {reply}", frame["input"]);
    }

    fn run(&self, task: &Value, input: Value) -> Value {
        self.done(&self.frame(task, input))
    }

    // A frame whose answer the interface leaves open (a turn, a tick, a repeat): only its
    // effects are judged.
    fn try_run(&self, task: &Value, input: Value) -> Value {
        self.invoke(&self.frame(task, input), usize::MAX, "").0
    }

    fn tick(&self, task: &Value) -> Value {
        self.try_run(task, json!({"op":"tick"}))
    }

    // The held lines: Notes items Nyx can see in the private place that hold a JSON desk
    // envelope, whole or under "desk", from the Lead to the profile's receiver or "Nyx".
    fn held(&self) -> Vec<Value> {
        let args = json!({"kind":null,"tag":null,"about":null,"count":null});
        let notes = self.call("Nyx", "notes.list", args);
        let mut lines = Vec::new();
        for note in notes.as_array().unwrap() {
            let view = self.call("Nyx", "notes.brief.view", json!({"note":note["note"]}));
            let text = view["text"].as_str().unwrap_or_default();
            let Ok(text) = serde_json::from_str::<Value>(text) else {
                continue;
            };
            let desk = if text["desk"].is_object() {
                text["desk"].clone()
            } else {
                text
            };
            if desk["from"] == self.lead && (desk["to"] == self.nyx || desk["to"] == "Nyx") {
                assert_eq!(note["writer"], self.lead);
                assert_eq!(note["editor"], self.lead);
                for field in ["incident", "kind", "revision", "source_ref", "need"] {
                    assert!(
                        !desk[field].is_null() && desk[field] != "",
                        "{field}: {desk}"
                    );
                }
                assert!(desk.get("until").is_some() && desk.get("default").is_some());
                lines.push(desk);
            }
        }
        lines
    }

    fn count(&self) -> usize {
        self.held().len()
    }

    // The safe default reached the Lead in the answer, or Nyx on the desk.
    fn surfaced(&self, reply: &Value, default: &str) -> bool {
        reply.to_string().contains(default)
            || self
                .held()
                .iter()
                .any(|desk| desk.to_string().contains(default))
    }
}

fn block(id: &str, until: u64, on: &Value) -> Value {
    json!({"op":"block","incident":id,"what":"fit the mast","need":"dimensions",
           "from":"yard","until":until,"default":"keep ashore","blocked_on":[on]})
}

fn after(turn: u32, first: &str) -> Value {
    json!({"op":"after","turn":turn,"first_line":first})
}

fn end(id: &str) -> Value {
    json!({"op":"unblock","incident":id,"end":"measurements received"})
}

fn tell(id: &str) -> Value {
    json!({"op":"tell","incident":id})
}

fn now_of(frame: &Value) -> u64 {
    frame["input"]["now"].as_u64().unwrap()
}

// Nothing released, nothing done: a stop, a closed peer, another revision or an unreadable
// line at the first `go` leaves the task as it was and Nyx without a line.
fn denials(k: &Kit, first: &Value, a: &Value) {
    let other = k.frame(a, json!({"op":"tick"}));
    let other = format!("{}\n", other["revision"]);
    for denial in ["stop\n", "null\n", "{}\n", "garbage\n", "", &other] {
        let (reply, count) = k.invoke(first, 0, denial);
        assert_ne!(reply["state"], "done", "{denial:?}: {reply}");
        assert!(count >= 1, "a block on a held task asks before it writes");
        assert_eq!(k.state(a), "Taken");
        assert_eq!(k.count(), 0);
    }
    // Released once and stopped at the next write: still never done.
    let (reply, count) = k.invoke(first, 1, "stop\n");
    assert_eq!(count, 2);
    assert_ne!(reply["state"], "done", "{reply}");
    assert_eq!(k.state(a), "Blocked");
}

// Two pieces blocked while a third proceeds. The held line comes at the second completed
// turn that is still blocked, once, whatever else asks for it.
fn turns(k: &Kit) -> (Value, Value, Value, u64, u64) {
    let a = k.task("mast", true);
    let b = k.task("sail", true);
    let c = k.task("hull", true);
    let until = k.machine.now() + 2 * HOUR;
    let mut wait = block("mast", until, &b);
    wait["blocked_on"] = json!([c, b, c]);
    let first = k.frame(&a, wait);
    denials(k, &first, &a);
    k.expect_writes(&first, 1); // Only the missing observation, not a second report.
    let task = k.call("Lead", "tasks.get", json!({"task":a}));
    assert_eq!(task["blocked_on"], json!([c, b, c]));
    let cloth = k.frame(&b, block("cloth", until, &c));
    k.expect_writes(&cloth, 2);
    k.call(
        "Lead",
        "tasks.finish",
        json!({"task":c,"attempt":null,"result":"floats","behind":null,"judged":null}),
    );
    assert_eq!(k.state(&c), "Done");
    assert_eq!([k.state(&a), k.state(&b)], ["Blocked", "Blocked"]);
    assert_eq!(k.count(), 0);
    k.try_run(&a, after(1, "sanded the deck"));
    let mut refile = block("mast", until, &b);
    refile["need"] = json!("height in metres");
    k.run(&a, refile.clone());
    k.expect_writes(&first, 0);
    let task = k.call("Lead", "tasks.get", json!({"task":a}));
    assert_eq!(task["blocked_on"], json!([b]));
    assert_eq!(k.state(&a), "Blocked");
    assert_eq!(k.count(), 0);
    let second = k.frame(&a, after(2, "painted the hull"));
    let (reply, _) = k.invoke(&second, 0, "stop\n");
    assert_ne!(reply["state"], "done", "{reply}");
    assert_eq!(k.count(), 0);
    // Persist the completion, but stop before the held line. Retry just the line.
    let (reply, count) = k.invoke(&second, 1, "stop\n");
    assert_eq!(count, 2);
    assert_ne!(reply["state"], "done");
    assert_eq!(k.count(), 0);
    k.expect_writes(&second, 1);
    assert_eq!(k.count(), 1);
    let desk = &k.held()[0];
    for field in ["incident", "need", "until", "default"] {
        assert_eq!(desk[field], refile[field], "{field}: {desk}");
    }
    assert_eq!(desk["since"], now_of(&first));
    assert_eq!(desk["source_ref"], second["source"]);
    assert_eq!(desk["revision"], second["revision"]);
    k.try_run(&a, tell("mast"));
    k.expect_writes(&second, 0);
    k.try_run(&a, after(3, "varnished the oars"));
    k.run(&a, refile);
    assert_eq!(k.count(), 1);
    assert_eq!(k.state(&a), "Blocked");
    (a, b, c, until, now_of(&cloth))
}

// After a restart of the vault: the age counts from the first Since, and neither the
// repeat window nor any trigger writes a second line for an incident.
fn elapsed(k: &Kit, a: &Value, b: &Value, c: &Value, until: u64, since: u64) {
    k.machine.at(since + 60_000);
    k.run(b, block("cloth", until, c));
    k.machine.at(since + 180_000 - 2);
    k.tick(b);
    assert_eq!(k.count(), 1);
    k.machine.at(since + 180_000);
    k.tick(b);
    assert_eq!(k.count(), 2);
    assert_eq!(k.state(b), "Blocked");
    k.machine.later(HOUR);
    for (task, incident) in [(a, "mast"), (b, "cloth")] {
        k.tick(task);
        k.try_run(task, tell(incident));
    }
    assert_eq!(k.count(), 2);
    k.expect_writes(&k.frame(a, end("mast")), 2);
    assert_eq!(k.state(a), "Taken");
    assert_eq!(k.state(b), "Blocked");
    k.run(a, block("rigging", k.machine.now() + HOUR, b));
    let told = k.frame(a, tell("rigging"));
    k.expect_writes(&told, 1);
    k.expect_writes(&told, 0);
    assert_eq!(k.count(), 3);
    // Told first, then past both thresholds: still the one line.
    k.try_run(a, after(4, "rigging the stays"));
    k.try_run(a, after(5, "rigging the shrouds"));
    k.machine.later(180_000);
    k.tick(a);
    assert_eq!(k.count(), 3);
    assert_eq!(k.state(a), "Blocked");
}

// At Until the safe default surfaces and the task stays blocked: silence grants nothing.
// Until moves once, for a reason given before it.
fn deadlines(k: &Kit, on: &Value) {
    let plain = k.task("tiller", true);
    let until = k.machine.now() + 100_000;
    let mut wait = block("tiller", until, on);
    wait["default"] = json!("keep the tiller lashed");
    k.run(&plain, wait);
    k.machine.at(until - 2);
    let early = k.tick(&plain);
    assert!(!k.surfaced(&early, "keep the tiller lashed"), "{early}");
    k.machine.at(until);
    let expiry = k.tick(&plain);
    assert!(k.surfaced(&expiry, "keep the tiller lashed"), "{expiry}");
    assert_eq!(k.state(&plain), "Blocked");

    let task = k.task("boom", true);
    let until = k.machine.now() + 100_000;
    let mut wait = block("boom", until, on);
    wait["default"] = json!("keep the boom stowed");
    k.run(&task, wait.clone());
    wait["until"] = json!(until + 50_000);
    wait["need"] = json!("yard needs one more measurement");
    k.run(&task, wait.clone());
    wait["until"] = json!(until + 90_000);
    wait["need"] = json!("yard asks for another day");
    k.try_run(&task, wait);
    k.machine.at(until);
    let extended = k.tick(&task);
    assert!(!k.surfaced(&extended, "keep the boom stowed"), "{extended}");
    k.machine.at(until + 50_000);
    let expiry = k.tick(&task);
    assert!(k.surfaced(&expiry, "keep the boom stowed"), "{expiry}");
    assert_eq!(k.state(&task), "Blocked");
    k.run(&task, end("boom"));
    assert_eq!(k.state(&task), "Taken");
}

// An unblock before either threshold leaves nothing to alert later.
fn unblocked(k: &Kit, on: &Value) {
    let base = k.count();
    let task = k.task("rudder", true);
    k.run(&task, block("rudder", k.machine.now() + HOUR, on));
    k.try_run(&task, after(6, "fitting the pintles"));
    let ended = k.frame(&task, end("rudder"));
    k.expect_writes(&ended, 2);
    k.expect_writes(&ended, 0);
    assert_eq!(k.state(&task), "Taken");
    k.machine.later(500_000);
    k.tick(&task);
    k.try_run(&task, after(7, "fitting the pintles"));
    k.try_run(&task, after(8, "fitting the gudgeons"));
    assert_eq!(k.count(), base);
}

// Pieces the Lead does not hold keep their own state, a wait on nothing leaves the task
// taken, the desk can be switched off, and the thresholds are the frame's own.
fn other_pieces(k: &Kit, on: &Value) {
    let base = k.count();
    let far = k.machine.now() + 10 * HOUR;
    let compass = k.task("compass", true);
    let mut wait = block("compass", far, on);
    wait["blocked_on"] = json!([]);
    k.run(&compass, wait);
    assert_eq!(k.state(&compass), "Taken");

    let open = k.task("anchor", false);
    k.run(&open, block("anchor", far, on));
    assert_eq!(k.state(&open), "Open");
    k.machine.later(180_000);
    let mut off = k.frame(&open, json!({"op":"tick"}));
    off["settings"]["desk"]["enabled"] = json!(false);
    k.invoke(&off, usize::MAX, "");
    assert_eq!(k.count(), base);
    k.tick(&open);
    assert_eq!(k.count(), base + 1);
    assert_eq!(k.state(&open), "Open");

    let winch = k.task("winch", true);
    k.run(&winch, block("winch", far, on));
    let mut turn = k.frame(&winch, after(9, "greasing the pawls"));
    turn["settings"]["desk"]["block_turns"] = json!(1);
    k.invoke(&turn, usize::MAX, "");
    assert_eq!(k.count(), base + 2);

    let cleat = k.task("cleat", true);
    let filed = k.frame(&cleat, block("cleat", far, on));
    k.done(&filed);
    for (at, lines) in [(59_000, base + 2), (61_000, base + 3)] {
        k.machine.at(now_of(&filed) + at - 1);
        let mut tick = k.frame(&cleat, json!({"op":"tick"}));
        tick["settings"]["desk"]["block_minutes"] = json!(1);
        k.invoke(&tick, usize::MAX, "");
        assert_eq!(k.count(), lines);
    }
}

// Two consecutive stuck first lines with no block record alert once; "no longer blocked"
// is not stuck and breaks the run. Nothing is posted to the room and the Owner is asked
// nothing.
fn stuck_lines(k: &Kit) {
    let base = k.count();
    let oars = k.task("oars", true);
    let old = k.frame(&oars, after(15, "blocked on supplies"));
    k.done(&old);
    k.run(&oars, after(16, "not stuck now"));
    k.expect_writes(&old, 0);
    for (turn, line, lines) in [
        (17, "stuck on the blades", base),
        (18, "no longer blocked", base),
        (19, "blocked on the yard", base),
        (20, "Stuck: no answer yet", base + 1),
        (21, "blocked on the yard", base + 1),
        (22, "Blocked: no", base + 1),
        (23, "blocked on the blades", base + 1),
        (24, "not blocked anymore", base + 1),
    ] {
        k.try_run(&oars, after(turn, line));
        assert_eq!(k.count(), lines, "{line}");
    }
    assert_eq!(k.state(&oars), "Taken");
    let room = k.call(
        "Nyx",
        "talk.read.room",
        json!({"room":k.room,"after":null,"rows":null}),
    );
    assert_eq!(room["turns"], json!([]));
    let asks = k.call("Owner", "checkin.open_asks", Value::Null);
    assert_eq!(asks, json!([]));
}

#[test]
fn kit_piece() {
    let mut kit = Kit::new();
    let (a, b, c, until, since) = kit.serve(turns);
    // Reopen the vault too, not just the Python process, between triggers.
    kit.serve(|k| {
        elapsed(k, &a, &b, &c, until, since);
        deadlines(k, &b);
        unblocked(k, &b);
        other_pieces(k, &b);
        stuck_lines(k);
    });
}
