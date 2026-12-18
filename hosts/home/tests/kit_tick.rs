//! Real catalogue, seats and wake control; only the installed worker and sink are stand-ins.
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::fs;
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
        for pack in ["notes", "talk"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.room = home.owner("scope.make_room", Value::Null);
        home
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({"verb":verb, "args":args, "place":self.place,
            "call":door::fresh_name()});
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

    fn enrol(&self, label: &str, power: Option<&str>) -> Value {
        let invite = self.owner(
            "people.invite",
            json!({"kind":"Agent", "label":label,
            "lasts":86_400_000, "by_link":false, "asks_account":false}),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        let holder = json!({"kind":"Person", "id":id});
        if let Some(power) = power {
            self.owner(
                "grant.give",
                json!({"holder":holder, "role":null, "powers":[power],
                "reach":{"At":self.place}, "kind":"Ordinary", "line_maxima":{}, "widens":null}),
            );
        } else {
            self.owner(
                "grant.give_role",
                json!({"holder":holder,
                "role":"member", "reach":{"At":self.place}}),
            );
        }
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
        id
    }

    fn seat(&self, label: &str, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.machine.folder().join(label)).unwrap();
        let params = json!({"verb":verb, "place":self.place, "args":args});
        let (mut reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].take()
    }

    fn profile(&self) -> Value {
        let lead = self.enrol("lead", None);
        self.enrol("carrier", Some("talk.wake.read"));
        self.enrol("reader", Some("memory.read"));
        self.enrol("files", Some("notes.brief.view"));
        self.enrol("desk", Some("notes.brief.view"));
        let dir = self.machine.folder();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        fs::copy(root.join("tools/house/kit/tick.py"), dir.join("tick.py")).unwrap();
        for name in ["files.py", "desk.py"] {
            fs::write(dir.join(name), WORKER).unwrap();
        }
        fs::write(dir.join("sink"), "").unwrap();
        json!({"vault":self.status["vault"], "place":self.place, "lead":lead, "room":self.room,
            "program":self.program, "door":self.seats, "state_dir":dir.join("issuer"),
            "carrier":dir.join("carrier"), "reader":dir.join("reader"),
            "workers":{"files":dir.join("files"), "desk":dir.join("desk")},
            "phase":"tick", "opening":null, "answered":null, "work":[]})
    }

    fn set(&self, key: &str, fields: Value) {
        let world = self.place["world"].as_str().unwrap();
        self.owner(
            "setting.set",
            json!({"key":key, "place":"Vault",
            "value":{"Map":{(world):{"Map":fields}}}}),
        );
    }

    fn enable(&self, p: &Value, alerts: bool) {
        self.set(
            "talk.lead.places",
            json!({"room":{"Text":self.room},
            "lead":{"Text":p["lead"]}, "files":{"Bool":true},
            "alerts":{"Bool":alerts}, "stack":{"Bool":true}}),
        );
    }

    fn control(&self, title: &str) -> Value {
        self.owner("notes.create", note(title, "wake-pause"))["note"].clone()
    }

    fn wake(&self, p: &Value) -> Value {
        let args = json!({"room":self.room, "lead":p["lead"]});
        self.seat("carrier", "talk.wake.read", args)
    }

    fn job(&self, class: &str, input: Value) -> Value {
        let source = self.seat("lead", "notes.create", note(class, "source"));
        json!({"class":class, "source":source["note"], "revision":source["pin"], "input":input})
    }

    fn command(&self, p: &Value) -> Command {
        let dir = self.machine.folder();
        let path = dir.join("profile");
        fs::write(&path, p.to_string()).unwrap();
        let mut command = Command::new("python3");
        command
            .env_clear()
            .env("ONEIRON_AS", dir.join("carrier"))
            .env("PRIVATE_READER", dir.join("reader"))
            .arg("-I")
            .arg(dir.join("tick.py"))
            .arg(path)
            .stdout(Stdio::piped());
        command
    }

    fn sink(&self) -> String {
        fs::read_to_string(self.machine.folder().join("sink")).unwrap()
    }

    fn step(&self, p: &Value) -> Value {
        finish(self.command(p).spawn().unwrap())
    }
}

fn note(title: &str, tag: &str) -> Value {
    json!({"kind":"observation", "title":title, "tags":[tag], "about":[],
        "text":"Review the pending dispatch for this place.",
        "overrides":{}, "source":"Observed", "written_from":[], "origin":null})
}

fn finish(child: Child) -> Value {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

const WORKER: &str = r#"
import json, os, signal, subprocess, sys
from pathlib import Path
root = Path(__file__).parent
op, = sys.argv[1:]
role = {'file':'files', 'alert':'desk', 'stack':'desk'}[op]
assert Path(__file__).stem == role
assert os.environ['ONEIRON_AS'] == str(root / role)
f = json.load(sys.stdin)
assert set(f) == set('vault place room lead phase source revision settings input'.split())
assert f['settings']['desk']['stack_delay_min'] >= 0
for private in ('carrier', 'reader'):
    assert str(root / private) not in str([dict(os.environ), sys.argv, f])
    assert not any((root / private) in fd.resolve().parents for fd in Path('/proc/self/fd').iterdir())
if f['input'].get('barrier') and not (root / 'ready').exists():
    (root / 'ready').touch()
    signal.alarm(20)
    signal.pause()
with os.fdopen(int(os.environ['ONEIRON_CONTROL_FD']), 'r+b', buffering=0) as pipe:
    pipe.write(('go ' + f['source'] + '\n').encode())
    assert json.loads(pipe.readline()) == f['revision']
cmd = [os.environ['ONEIRON_PROGRAM'], '--as', os.environ['ONEIRON_AS'], 'call',
       'notes.brief.view', '--place', json.dumps(f['place']), '--args-stdin']
seen = subprocess.check_output(cmd, input=json.dumps({'note':f['source']}).encode())
note = json.loads(seen)['output']['note']
assert note['pin'] == f['revision'] and note['writer'] == note['editor'] == f['lead']
if f['input'].get('active') and os.fork() == 0:
    signal.alarm(20)
    signal.pause()
with (root / 'sink').open('a') as sink:
    print(op, file=sink)
if f['input'].get('active'):
    signal.alarm(20)
    signal.pause()
if f['input'].get('crash'):
    os.kill(os.getpid(), signal.SIGKILL)
print(json.dumps(dict(state='done', refs=[f['source']], reason='ok')))
"#;

fn enrolment(home: &Home, p: &mut Value) {
    p["work"] = json!([home.job("alerts", json!({}))]);
    assert_eq!(home.step(p)["state"], "waiting");
    home.enable(p, true);
    assert_eq!(home.step(p)["state"], "waiting");
    home.set(
        "talk.wake.clock",
        json!({"gap_s":{"Int":73}, "per_hour":{"Int":9},
        "deadline_s":{"Int":4181}}),
    );
    assert_eq!(home.step(p)["state"], "waiting");
    let first = home.control("resumed");
    assert_eq!(home.wake(p)["clock"]["stop_revision"], first);
    home.seat("lead", "notes.create", note("resumed", "wake-pause"));
    assert!(home.wake(p)["clock"].is_null());
    assert_eq!(home.step(p)["state"], "waiting");
    let second = home.control("resumed");
    assert_ne!(second, first);
    assert_eq!(home.wake(p)["clock"]["stop_revision"], second);
    let mut wrong = p.clone();
    wrong["lead"] = home.status["first_person"].clone();
    assert_eq!(home.step(&wrong)["state"], "waiting");
    assert!(home.sink().is_empty());
    let mut run = home.command(p);
    let a = run.spawn().unwrap();
    let b = run.spawn().unwrap();
    assert_eq!(finish(a)["state"], "done");
    assert_eq!(finish(b)["state"], "done");
    assert_eq!(home.sink(), "alert\n");
}

fn post(room: &Value, head: &Value, answer: &Value) -> Value {
    json!({"placing":{"room":room, "thread":null, "head":head, "answers":answer,
        "addressed":[], "once_for":null, "continues":null, "regenerates":null,
        "started_session":null}, "parts":[{"text":"words", "quote":null}],
        "end":"Complete", "level":null})
}

fn boundaries(home: &Home, p: &mut Value) {
    home.enable(p, false);
    p["work"] = json!([home.job("stack", json!({}))]);
    assert_eq!(home.step(p)["state"], "waiting");
    let opening = home.owner(
        "talk.turn.post",
        post(&home.room, &Value::Null, &Value::Null),
    );
    p["phase"] = json!("before");
    p["work"] = json!([]);
    assert_eq!(home.step(p)["state"], "waiting");
    assert_eq!(home.sink(), "alert\n");
    p["opening"] = opening["turn"].clone();
    assert_eq!(home.step(p)["state"], "done");
    assert_eq!(home.step(p)["state"], "waiting");
    assert_eq!(home.sink(), "alert\nstack\n");
    p["work"] = json!([
        home.job("alerts", json!({})),
        home.job("files", json!({"approved":true}))
    ]);
    p["phase"] = json!("after");
    assert_eq!(home.step(p)["state"], "waiting");
    assert_eq!(home.sink(), "alert\nstack\n");
    let reply = post(&home.room, &opening["head"], &opening["messages"][0]);
    p["answered"] = home.seat("lead", "talk.turn.post", reply)["turn"].clone();
    assert_eq!(home.step(p)["state"], "done");
    assert_eq!(home.sink(), "alert\nstack\nfile\n");
    assert_eq!(home.wake(p)["takes"], 0);
    p["work"][1]["input"]["changed"] = json!(true);
    assert_eq!(home.step(p)["state"], "refused");
    assert_eq!(home.sink(), "alert\nstack\nfile\n");
}

fn interrupted(home: &Home, p: &mut Value) {
    p["work"] = json!([home.job("stack", json!({"important":true, "active":true}))]);
    let mut active = home.command(p).spawn().unwrap();
    let start = Instant::now();
    while !home.sink().ends_with("file\nstack\n") {
        assert!(active.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(20));
    }
    home.control("paused");
    let stop = Instant::now();
    assert_eq!(finish(active)["state"], "unknown");
    assert!(stop.elapsed() < Duration::from_secs(5));
    assert_eq!(home.step(p)["state"], "unknown");
    home.control("resumed");
    assert_eq!(home.step(p)["state"], "unknown");
    p["work"] = json!([home.job("files", json!({"approved":true, "crash":true}))]);
    assert_eq!(home.step(p)["state"], "unknown");
    assert_eq!(home.step(p)["state"], "unknown");
    assert_eq!(home.sink(), "alert\nstack\nfile\nstack\nfile\n");
}

fn stale_before_release(home: &Home, p: &mut Value) {
    p["phase"] = json!("tick");
    p["opening"] = Value::Null;
    p["answered"] = Value::Null;
    p["work"] = json!([home.job("stack", json!({"barrier":true}))]);
    assert_eq!(home.step(p)["state"], "waiting");
    let key = "talk.lead.defaults";
    let mut defaults = home.owner("setting.read", json!(key))["value"].clone();
    defaults["Map"]["desk"]["Map"]["stack_delay_min"] = json!({"Int":0});
    home.owner(
        "setting.set",
        json!({"key":key, "place":"Vault", "value":defaults}),
    );
    let before = home.sink();
    let mut blocked = home.command(p).spawn().unwrap();
    let start = Instant::now();
    while !home.machine.folder().join("ready").exists() {
        assert!(blocked.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(20));
    }
    // Even another real resume invalidates the old permit. No 'go' was sent,
    // so the next step can still deliver the aged digest once.
    home.control("resumed");
    let changed = Instant::now();
    assert_eq!(finish(blocked)["state"], "waiting");
    assert!(changed.elapsed() < Duration::from_secs(5));
    assert_eq!(home.sink(), before);
    p["work"] = json!([]);
    assert_eq!(home.step(p)["state"], "done");
    assert_eq!(home.step(p)["state"], "waiting");
    assert_eq!(home.sink(), format!("{before}stack\n"));
}

#[test]
fn kit_piece() {
    let home = Home::start();
    let mut profile = home.profile();
    enrolment(&home, &mut profile);
    boundaries(&home, &mut profile);
    interrupted(&home, &mut profile);
    stale_before_release(&home, &mut profile);
}

fn waiting(reason: &str) -> Value {
    json!({"state":"waiting", "refs":[], "reason":reason})
}

/// Puts the next step at `phase`, with these turns and this work.
fn stage(p: &mut Value, phase: &str, opening: &Value, answered: &Value, work: &[&Value]) {
    p["phase"] = json!(phase);
    p["opening"] = opening.clone();
    p["answered"] = answered.clone();
    p["work"] = json!(work);
}

/// Two idle ticks once a hold is lifted: the first files the last job, answered while held, and
/// no later tick files it again; the two jobs never answered stay pending at both.
fn released(home: &Home, p: &mut Value, work: [&Value; 3], sink: &str) {
    stage(p, "tick", &Value::Null, &Value::Null, &work);
    let filed = json!({"state":"done", "refs":[work[2]["source"]], "reason":"ok"});
    let step = json!({"state":"done", "reason":"step",
        "refs":[waiting("pending"), waiting("pending"), filed]});
    for _ in 0..2 {
        assert_eq!(home.step(p), step);
        assert_eq!(home.sink(), sink);
    }
}

/// A files job leaves only with its turn's answer on record: a turn that ended unanswered, or a
/// tick that never saw an answer, leaves it pending at every later tick, while a job answered
/// during a stop, or while files was off, is filed once by the first tick after the hold.
#[test]
fn files_need_answered() {
    let home = Home::start();
    let mut p = home.profile();
    home.enable(&p, false);
    home.set(
        "talk.wake.clock",
        json!({"gap_s":{"Int":73}, "per_hour":{"Int":9},
        "deadline_s":{"Int":4181}}),
    );
    home.control("resumed");
    let none = Value::Null;
    let opening = home.owner(
        "talk.turn.post",
        post(&home.room, &Value::Null, &Value::Null),
    );
    let turn = opening["turn"].clone();
    // The turn ends without an answer (stopped or failed): the job is reserved, not filed.
    let unanswered = home.job("files", json!({"approved":true}));
    stage(&mut p, "after", &turn, &none, &[&unanswered]);
    assert_eq!(home.step(&p), waiting("pending"));
    stage(&mut p, "tick", &none, &none, &[&unanswered]);
    assert_eq!(home.step(&p), waiting("pending"));
    assert_eq!(home.step(&p), waiting("pending"));
    // Seen first at a tick, a job has no answer either.
    let unseen = home.job("files", json!({"approved":true}));
    stage(&mut p, "tick", &none, &none, &[&unseen]);
    assert_eq!(home.step(&p), waiting("pending"));
    assert!(home.sink().is_empty());
    let reply = post(&home.room, &opening["head"], &opening["messages"][0]);
    let answer = home.seat("lead", "talk.turn.post", reply)["turn"].clone();
    // Answered while the kit is stopped: held with its answer until the resume.
    let stopped = home.job("files", json!({"approved":true}));
    home.control("paused");
    stage(&mut p, "after", &turn, &answer, &[&stopped]);
    assert_eq!(home.step(&p), waiting("no-permission"));
    assert!(home.sink().is_empty());
    home.control("resumed");
    released(&home, &mut p, [&unanswered, &unseen, &stopped], "file\n");
    // Answered while files is switched off: held with its answer until it is on again.
    let switched = home.job("files", json!({"approved":true}));
    home.set(
        "talk.lead.places",
        json!({"room":{"Text":home.room},
        "lead":{"Text":p["lead"]}, "files":{"Bool":false},
        "alerts":{"Bool":false}, "stack":{"Bool":true}}),
    );
    stage(&mut p, "after", &turn, &answer, &[&switched]);
    assert_eq!(home.step(&p), waiting("disabled"));
    assert_eq!(home.sink(), "file\n");
    home.enable(&p, false);
    released(
        &home,
        &mut p,
        [&unanswered, &unseen, &switched],
        "file\nfile\n",
    );
}
