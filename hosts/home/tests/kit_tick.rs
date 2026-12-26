//! The kit's tick: one serialized step that sends each job of the lead's to its worker, once, under the
//! wake's own controls. A job leaves only while the place lets it; a pause ends what runs, and an outcome
//! nobody can tell is never tried again.
use proofs_host::kit::{Kit, TREE};
use proofs_host::program::{Seat, note, program, wait_for, with};
use serde_json::{Value, json};
use std::fs;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Both workers: each proves its launch, asks for its release, reads its source as its own seat and writes
/// one line into the sink. The job's input says where it then waits or dies.
const WORKER: &str = r#"
import json, os, signal, subprocess, sys
from pathlib import Path
root, op = Path(__file__).parent, sys.argv[1]
assert os.environ['ONEIRON_AS'] == str(root / {'file':'files', 'alert':'desk', 'stack':'desk'}[op])
f = json.load(sys.stdin)
assert not any(str(root / private) in str([dict(os.environ), sys.argv, f]) for private in ('carrier', 'reader'))
if f['input'].get('barrier') and not (root / 'ready').exists():
    (root / 'ready').touch(); signal.alarm(20); signal.pause()
with os.fdopen(int(os.environ['ONEIRON_CONTROL_FD']), 'r+b', buffering=0) as pipe:
    pipe.write(('go ' + f['source'] + '\n').encode())
    assert json.loads(pipe.readline()) == f['revision']
cmd = [os.environ['ONEIRON_PROGRAM'], '--as', os.environ['ONEIRON_AS'], 'call',
       'notes.brief.view', '--place', json.dumps(f['place']), '--args-stdin']
seen = json.loads(subprocess.check_output(cmd, input=json.dumps({'note':f['source']}).encode()))['output']['note']
assert seen['pin'] == f['revision'] and seen['writer'] == f['lead']
print(op, file=(root / 'sink').open('a'), flush=True)
if f['input'].get('active'):
    signal.alarm(20); signal.pause()
if f['input'].get('crash'):
    os.kill(os.getpid(), signal.SIGKILL)
print(json.dumps(dict(state='done', refs=[f['source']], reason='ok')))
"#;

struct Desk {
    kit: Kit,
    lead: Seat,
    room: Value,
    profile: Value,
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("tick", &["notes", "talk"]);
        let lead = kit.member_seat("lead");
        let others = [
            ("carrier", "talk.wake.read"),
            ("reader", "memory.read"),
            ("files", "notes.brief.view"),
            ("desk", "notes.brief.view"),
        ];
        let [carrier, reader, files, desk] = others.map(|(label, power)| {
            let seat = kit.seat(label);
            kit.give(seat.holder(), &[power]);
            seat
        });
        let room = kit.room(&[&lead, &carrier, &reader, &files, &desk]);
        fs::copy(
            format!("{TREE}/tools/house/kit/tick.py"),
            kit.file("tick.py"),
        )
        .unwrap();
        for (name, words) in [("files.py", WORKER), ("desk.py", WORKER), ("sink", "")] {
            fs::write(kit.file(name), words).unwrap();
        }
        let profile = json!({"vault":kit.status["vault"], "place":kit.place, "lead":lead.id, "room":room,
            "program":program(), "door":kit.seats, "state_dir":kit.file("issuer"), "carrier":carrier.folder,
            "reader":reader.folder, "workers":{"files":files.folder, "desk":desk.folder},
            "phase":"tick", "opening":null, "answered":null, "work":[]});
        let desk = Desk {
            kit,
            lead,
            room,
            profile,
        };
        let limits = json!({"gap_s":{"Int":73}, "per_hour":{"Int":9}, "deadline_s":{"Int":4181}});
        desk.set("talk.wake.clock", limits);
        desk
    }

    /// What the Owner sets for this world.
    fn set(&self, key: &str, fields: Value) {
        let world = self.kit.place["world"].as_str().unwrap();
        self.kit.set(key, json!({"Map":{(world):{"Map":fields}}}));
    }

    fn enable(&self, files: bool) {
        self.set(
            "talk.lead.places",
            json!({"room":{"Text":self.room}, "lead":{"Text":self.lead.id},
            "files":{"Bool":files}, "alerts":{"Bool":true}, "stack":{"Bool":true}}),
        );
    }

    fn control(&self, title: &str) {
        self.kit.owner(
            "notes.create",
            note("observation", title, "", &["wake-pause"]),
        );
    }

    fn job(&self, class: &str, input: Value) -> Value {
        let words = "Review the pending dispatch.";
        let source = self.kit.written(
            &self.lead,
            &self.kit.place,
            "observation",
            class,
            words,
            &["source"],
        );
        json!({"class":class, "source":source["note"], "revision":source["pin"], "input":input})
    }

    /// One step at a phase over these jobs.
    fn start(&self, change: Value, work: &[&Value]) -> Child {
        static NEXT_PROFILE: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_PROFILE.fetch_add(1, Ordering::Relaxed);
        let path = self.kit.file(&format!("profile-{id}"));
        let profile = with(&with(&self.profile, json!({"work":work})), change);
        fs::write(&path, profile.to_string()).unwrap();
        let mut command = Command::new("python3");
        command
            .env_clear()
            .arg("-I")
            .arg(self.kit.file("tick.py"))
            .arg(path);
        command.stdout(Stdio::piped()).spawn().unwrap()
    }

    /// The state of an idle step, and the jobs that have reached a worker's end by then.
    fn tick(&self, work: &[&Value]) -> (String, String) {
        self.step(json!({}), work)
    }

    fn step(&self, change: Value, work: &[&Value]) -> (String, String) {
        (finish(self.start(change, work)), self.sink())
    }

    fn sink(&self) -> String {
        let sink = fs::read_to_string(self.kit.file("sink")).unwrap();
        sink.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn finish(child: Child) -> String {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    reply["state"].as_str().unwrap().into()
}

fn is(state: &str, sink: &str) -> (String, String) {
    (state.into(), sink.into())
}

#[test]
fn kit_piece() {
    let desk = Desk::new();
    let alert = desk.job("alerts", json!({}));
    // Nothing leaves before the place is enrolled and a resume of the Owner's own stands.
    assert_eq!(desk.tick(&[&alert]), is("waiting", ""));
    desk.enable(true);
    let place = &desk.kit.place;
    desk.kit.written(
        &desk.lead,
        place,
        "observation",
        "resumed",
        "said the lead herself",
        &["wake-pause"],
    );
    assert_eq!(desk.tick(&[&alert]), is("waiting", ""));
    desk.control("resumed");
    // Two steps at once send it once.
    let both = [(); 2].map(|()| desk.start(json!({}), &[&alert]));
    assert_eq!(
        (both.map(finish), desk.sink()),
        (["done", "done"].map(String::from), "alert".into())
    );
    // A pause ends what runs; what became of it nobody knows, so it is not tried again. Nor is a crash.
    let active = desk.job("alerts", json!({"active":true}));
    let running = desk.start(json!({}), &[&active]);
    wait_for("the worker", || {
        (desk.sink() == "alert alert").then_some(())
    });
    desk.control("paused");
    assert_eq!(finish(running), "unknown");
    desk.control("resumed");
    assert_eq!(desk.tick(&[&active]), is("unknown", "alert alert"));
    let crash = desk.job("alerts", json!({"crash":true}));
    for _ in 0..2 {
        assert_eq!(desk.tick(&[&crash]), is("unknown", "alert alert alert"));
    }
    // A new resume ends an old permission before its worker was let go: the job is still to be done, once.
    let barrier = desk.job("alerts", json!({"barrier":true}));
    let held = desk.start(json!({}), &[&barrier]);
    wait_for("the barrier", || {
        desk.kit.file("ready").exists().then_some(())
    });
    desk.control("resumed");
    assert_eq!(
        (finish(held), desk.sink()),
        is("waiting", "alert alert alert")
    );
    assert_eq!(
        desk.tick(&[&barrier]),
        is("done", "alert alert alert alert")
    );
}

/// A files job leaves only with its turn's answer on record. Answered during a stop, or while files was
/// off, it is filed once by the first tick after the hold.
#[test]
fn files_need_answered() {
    let desk = Desk::new();
    desk.enable(true);
    desk.control("resumed");
    let asked = desk.kit.owner(
        "talk.turn.post",
        desk.kit.post(&desk.room, "words", json!([])),
    );
    let mut reply = desk.kit.post(&desk.room, "words", json!([]));
    reply["placing"]["answers"] = asked["messages"][0].clone();
    let reply = desk.kit.by(&desk.lead, "talk.turn.post", reply);
    let after = json!({"phase":"after", "opening":asked["turn"], "answered":reply["turn"]});
    let [unanswered, stopped, switched] =
        [(); 3].map(|()| desk.job("files", json!({"approved":true})));
    assert_eq!(desk.tick(&[&unanswered]), is("waiting", ""));
    desk.control("paused");
    assert_eq!(desk.step(after.clone(), &[&stopped]), is("waiting", ""));
    desk.control("resumed");
    desk.enable(false);
    assert_eq!(desk.step(after.clone(), &[&switched]), is("waiting", ""));
    desk.enable(true);
    for _ in 0..2 {
        assert_eq!(
            desk.tick(&[&unanswered, &stopped, &switched]),
            is("done", "file file")
        );
    }
    // The same source with another input is refused.
    let changed = with(&stopped, json!({"input":{"approved":true, "changed":true}}));
    assert_eq!(desk.step(after, &[&changed]).0, "refused");
}
