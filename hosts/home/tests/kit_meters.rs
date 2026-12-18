//! Provider usage goes through the linked program and the viewer's own seat.
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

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
            .spawn()
            .unwrap();
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
            room: Value::Null,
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

    fn source(&self, writer: &Seat, meter: &Seat, lead: &Seat) -> Value {
        let args = json!({"kind":"observation", "title":"Usage meter", "tags":[], "about":[],
            "text":json!({"meter":meter.id, "lead":lead.id}).to_string(), "overrides":{},
            "source":"Generated", "written_from":[], "origin":null});
        let params = json!({"verb":"notes.create", "place":self.place, "args":args});
        let key = OwnKey::open(&writer.folder).unwrap();
        let (mut reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].take()
    }

    fn piece(&self, seat: &Seat, op: &str, frame: &Value, answer: &str) -> Value {
        // Give the child a two-way descriptor at fd 2; stdout is the reply alone.
        let (peer, child) = UnixStream::pair().unwrap();
        let mut process = Command::new("python3")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "tools/house/kit/meters.py", op])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)))
            .spawn()
            .unwrap();
        serde_json::to_writer(process.stdin.take().unwrap(), frame).unwrap();
        let mut control = BufReader::new(peer);
        let mut line = String::new();
        control.read_line(&mut line).unwrap();
        if !line.is_empty() {
            assert_eq!(line, format!("go {}\n", frame["source"].as_str().unwrap()));
            writeln!(control.get_mut(), "{answer}").unwrap();
        }
        drop(control);
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        if reply["state"] == "done" {
            assert!(!line.is_empty());
        } else {
            assert_eq!(reply["refs"], json!([]));
        }
        assert_public(&reply);
        reply
    }
}

fn assert_public(value: &Value) {
    let text = value.to_string();
    for private in ["hidden-org", "hidden-seat", "raw-failure", "outside-room"] {
        assert!(!text.contains(private), "{private} leaked");
    }
}

fn reading(holder: &Seat, alias: &str, kind: &str, window: u32, week: u32) -> Value {
    json!({"holder":holder.id, "provider":"cloud", "alias":alias, "as_of_ms":99_000,
        "window":{"kind":kind, "percent":window}, "week":{"kind":kind, "percent":week},
        "credits":12, "units":"tokens", "reset_ms":150_000, "lapse_ms":200_000,
        "share":"commons", "estimate":false, "unmetered":false, "occupied_seconds":8000,
        "org":"hidden-org", "seat":"hidden-seat", "diagnostic":"raw-failure"})
}

fn check_report(report: &Value) {
    let accounts = &report["json"]["accounts"];
    assert_eq!(accounts.as_array().unwrap().len(), 3);
    let first = &accounts[0];
    assert_eq!(first["alias"], "blue");
    assert_eq!(first["window_used_pct"], 85);
    assert_eq!(first["week_used_pct"], 32);
    assert_eq!(first["action_due"], true);
    assert_eq!(accounts[1]["alias"], "old");
    assert_eq!(accounts[1]["availability"], "stale");
    assert!(accounts[1]["window_used_pct"].is_null());
    assert_eq!(accounts[2]["alias"], "amber");
    assert_eq!(accounts[2]["window_used_pct"], 40);
    assert_eq!(accounts[2]["week_used_pct"], 60);
    assert_eq!(accounts[2]["availability"], "estimate");
    assert_eq!(accounts[2]["action_due"], false);
    let lines: Vec<_> = report["phone"].as_str().unwrap().lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains("window 85% USED | week 32% USED"));
    assert!(lines[0].contains("action due"));
    assert!(lines[1].contains("window unknown"));
}

#[test]
fn kit_piece() {
    let home = Home::start();
    let meter = home.enrol("meter");
    let holder = home.enrol("holder");
    let peer = home.enrol("peer");
    let source = home.source(&meter, &meter, &holder);
    let pin = source["pin"].to_string();
    let mut amber = reading(&holder, "amber", "used", 40, 60);
    amber["estimate"] = json!(true);
    let mut old = reading(&holder, "old", "used", 10, 20);
    old["as_of_ms"] = json!(1);
    old["window"] = Value::Null;
    let mut outside = reading(&holder, "outside-room", "used", 99, 99);
    outside["holder"] = home.status["machine"].clone();
    let mut frame = json!({"vault":home.status["vault"], "place":home.place, "room":home.room,
        "lead":holder.id, "source":source["note"], "revision":source["pin"], "phase":"tick",
        "settings":{"desk":{"meter_age_s":30, "meter_alert_used_pct":80}},
        "input":{"meter":meter.id, "now_ms":100_000, "readings":[amber, old, outside,
            reading(&holder,"blue", "left", 15, 68)]}});
    assert_ne!(home.piece(&peer, "refresh", &frame, &pin)["state"], "done");
    assert_ne!(
        home.piece(&meter, "refresh", &frame, "stop")["state"],
        "done"
    );
    let written = home.piece(&meter, "refresh", &frame, &pin);
    assert_eq!(written["state"], "done");
    let notes = home.owner("notes.list", json!({"kind":"observation"}));
    assert_eq!(notes.as_array().unwrap().len(), 2);
    let stored = home.owner("notes.brief.view", json!({"note":written["refs"][0]}));
    assert_eq!(stored["note"]["writer"], meter.id);
    assert_public(&stored);

    frame["phase"] = json!("read");
    frame["input"].as_object_mut().unwrap().remove("readings");
    let read = |seat: &Seat, f: &Value| {
        let reply = home.piece(seat, "read", f, &pin);
        assert_eq!(reply["state"], "done");
        reply["refs"][0].clone()
    };
    let report = read(&holder, &frame);
    check_report(&report);
    assert_eq!(read(&peer, &frame), report);
    frame["settings"]["desk"]["meter_alert_used_pct"] = json!(90);
    let changed = read(&holder, &frame);
    let mut blue = report["json"]["accounts"][0].clone();
    blue["action_due"] = json!(false);
    assert_eq!(changed["json"]["accounts"][2], blue);

    assert_ne!(home.piece(&peer, "read", &frame, "null")["state"], "done");
    let fake = home.source(&peer, &meter, &holder);
    let mut wrong = frame.clone();
    wrong["source"] = fake["note"].clone();
    wrong["revision"] = fake["pin"].clone();
    assert_ne!(
        home.piece(&holder, "read", &wrong, &fake["pin"].to_string())["state"],
        "done"
    );
    let grants = home.owner("grant.show", Value::Null);
    let grant = grants["grants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pair| pair[0]["holder"]["id"] == peer.id)
        .unwrap();
    home.owner("grant.take_back", json!({"grant":grant[0]["id"]}));
    assert_ne!(home.piece(&peer, "read", &frame, &pin)["state"], "done");
}
