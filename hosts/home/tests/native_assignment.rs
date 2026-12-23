//! A task given to a builder, checked over the seats' door before and after its claim: the very task, place,
//! builder, revision and brief, and nothing claimed by looking.
#[path = "../src/native/assignment.rs"]
mod assignment;

use assignment::{DoorReader, Stop, Target, Verified, brief_digest, verify};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use host_node::door;
use pack_tasks::forms::{Brief, BriefSeen, DispatchSeen, Role, TaskSeen, TaskState};
use proofs_host::program::{Home, Seat, read, task, with, world};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct Table {
    home: Home,
    builder: Seat,
    brief: Value,
}

impl Table {
    /// A task of the brief, given to the builder; what else its creation says.
    fn given(&self, more: Value) -> Value {
        let args = with(
            &with(&task("Bind the book"), json!({"brief": self.brief})),
            more,
        );
        let task = self.home.owner("tasks.create", args)["task"].take();
        self.home.owner(
            "tasks.dispatch",
            json!({"gives": [{"task": task, "to": self.builder.id}]}),
        );
        task
    }

    fn target(&self, task: &Value) -> Target {
        let brief: Brief = read(&self.brief);
        Target {
            table: read(&self.home.place),
            task: read(task),
            builder: read(&self.builder.id),
            revision: 1,
            digest: brief_digest(&brief).unwrap().0,
            claimed_try: None,
        }
    }

    fn check(&self, by: &Seat, target: &Target) -> Result<Verified, Stop> {
        verify(&mut DoorReader::new(&self.home.seats, &by.key()), target)
    }
}

#[test]
fn native_assignment() {
    let home = Home::with(&["tasks"]);
    let (builder, other) = (home.seat("builder"), home.seat("other"));
    let powers = ["memory.read", "tasks.get", "tasks.brief"];
    home.give(builder.holder(), &[&powers[..], &["tasks.accept"]].concat());
    home.give(other.holder(), &powers);
    let brief = with(
        &task("")["brief"],
        json!({"objective": "Bind", "limits": ["no glue"], "done_means": ["bound"]}),
    );
    let table = Table {
        home,
        builder,
        brief,
    };
    let (home, builder) = (&table.home, &table.builder);
    let task = table.given(json!({}));
    let target = table.target(&task);

    let seen = table.check(builder, &target).unwrap();
    assert_eq!(
        (json!(seen.brief), json!(seen.key.key.len())),
        (table.brief.clone(), json!(33))
    );
    assert!(
        table.check(builder, &target).is_ok(),
        "looking claims nothing"
    );
    let wrong: [(fn(&mut Target), fn(&Stop) -> bool); 5] = [
        (
            |t| t.digest[31] ^= 1,
            |stop| matches!(stop, Stop::DigestMismatch { .. }),
        ),
        (
            |t| t.revision = 2,
            |stop| matches!(stop, Stop::RevisionMismatch { .. }),
        ),
        (
            |t| t.builder = t.task,
            |stop| matches!(stop, Stop::WrongAssignee { .. }),
        ),
        (
            |t| t.claimed_try = Some(t.task),
            |stop| {
                matches!(
                    stop,
                    Stop::WrongState {
                        expected: TaskState::Taken,
                        ..
                    }
                )
            },
        ),
        (|t| t.task = t.builder, |stop| matches!(stop, Stop::Door(_))),
    ];
    for (change, expected) in wrong {
        let mut target = target.clone();
        change(&mut target);
        let stop = table.check(builder, &target).unwrap_err();
        assert!(expected(&stop), "{stop}");
    }
    let elsewhere = Target {
        table: read(&world()),
        ..target.clone()
    };
    assert!(table.check(builder, &elsewhere).is_err());

    // A change of the brief ends the old revision, and a task that waits on another is not ready.
    let waiting = table.given(json!({ "waits_on": [task] }));
    let stop = table.check(builder, &table.target(&waiting)).unwrap_err();
    assert!(
        matches!(stop, Stop::NotReady | Stop::WrongState { .. }),
        "{stop}"
    );

    // Once claimed, it is the claimant's own try alone.
    let taken = home.by(builder, "tasks.accept", json!({ "task": task }));
    assert_eq!(taken["state"], "Taken", "{taken}");
    let stop = table.check(builder, &target).unwrap_err();
    assert!(matches!(
        stop,
        Stop::WrongState {
            expected: TaskState::Assigned,
            ..
        }
    ));
    let claimed = home.by(builder, "tasks.get", json!({ "task": task }));
    let own = Target {
        claimed_try: Some(read(&claimed["attempt"])),
        ..target.clone()
    };
    assert!(table.check(builder, &own).is_ok());
    let foreign = Target {
        claimed_try: Some(target.task),
        ..target
    };
    assert!(matches!(
        table.check(builder, &foreign),
        Err(Stop::TryMismatch { .. })
    ));
}

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("host.tests.native_assignment"),
        &[label.as_bytes()],
    )
}

struct MockDoor {
    sock: PathBuf,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

impl MockDoor {
    fn start(replies: Vec<Value>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("mock-seats");
        let listener = UnixListener::bind(&sock).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let mut queue: VecDeque<Value> = replies.into();
        let challenge = json!({
            "vault": null,
            "machine": id("mock-machine"),
            "nonce": vec![7u8; 32],
            "at": 1,
        });
        let handle = std::thread::spawn(move || {
            for incoming in listener.incoming() {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = incoming else {
                    break;
                };
                let mut line = String::new();
                if BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap_or(0)
                    == 0
                {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap();
                let reply = match req["method"].as_str().unwrap_or("") {
                    "beat" => json!({"jsonrpc": "2.0", "id": 1, "result": {"ok": true}}),
                    "challenge" => json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"challenges": [{"challenge": challenge}]}
                    }),
                    "call" => queue.pop_front().unwrap_or_else(|| {
                        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32601, "message": "unexpected extra call"}})
                    }),
                    _ => json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32601, "message": "unexpected"}}),
                };
                let _ = writeln!(stream, "{reply}");
                let _ = stream.flush();
            }
        });
        Self {
            sock,
            stop,
            handle: Some(handle),
            _dir: dir,
        }
    }
}

impl Drop for MockDoor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.sock);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

// Guards against work proceeding at a table the dispatch never confirmed.
#[test]
fn a_wrong_place_dispatch_does_not_verify_at_the_requested_table() {
    let table = Place::whole_world(id("table-world"));
    let sub_place = Place {
        facet: Axis::One(id("sub-facet")),
        ..table
    };
    let (task_id, builder) = (id("task"), id("builder"));
    let brief = Brief {
        objective: "Bind".into(),
        intent: "verify the dispatch place".into(),
        limits: vec!["no claim".into()],
        done_means: vec!["bound".into()],
        ..Default::default()
    };
    let (digest, _) = brief_digest(&brief).unwrap();
    let seen = TaskSeen {
        task: task_id,
        line: "Bind the book".into(),
        role: Role::Task,
        state: TaskState::Assigned,
        ready: true,
        parent: None,
        waits_on: vec![],
        due: None,
        type_ref: None,
        owner: Some(id("owner")),
        assignee: Some(builder),
        holder: None,
        attempt: None,
        partner: None,
        open_to_take: false,
        watch: false,
        blocked_on: vec![],
        fork: None,
        brief: Some(brief.clone()),
        result: None,
        ask: None,
        key: RowKey::by_id(TABLE_ENTITY, task_id),
        done_at: None,
    };
    let dispatch = DispatchSeen {
        task: task_id,
        place: sub_place,
        given: id("given"),
        by: id("owner"),
        to: builder,
        attempt: None,
        revision: 1,
        digest,
        versions: vec![],
    };
    let mut task_bytes = postcard::to_allocvec(&seen).unwrap();
    let view = postcard::to_allocvec(&Some(dispatch)).unwrap();
    let view_len = u32::try_from(view.len()).unwrap();
    task_bytes.extend(view);
    task_bytes.extend(view_len.to_le_bytes());
    let brief_seen = BriefSeen {
        task: task_id,
        revision: 1,
        newest: 1,
        brief: brief.clone(),
        priority: None,
    };
    let brief_hex = hex::encode(&postcard::to_allocvec(&brief_seen).unwrap());
    let done = |verb: &str, output_raw: String| {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "answer": "done",
                "output_raw": output_raw,
                "receipt": {"verb": verb, "end": "Applied", "place": table, "changed": [], "acts": []}
            }
        })
    };
    let mock = MockDoor::start(vec![
        done("tasks.get", hex::encode(&task_bytes)),
        done("tasks.brief", brief_hex.clone()),
        done("tasks.brief", brief_hex),
    ]);
    let key_dir = tempfile::tempdir().unwrap();
    let key = door::OwnKey::make(&key_dir.path().join("key")).unwrap();
    let target = Target {
        table,
        task: task_id,
        builder,
        revision: 1,
        digest,
        claimed_try: None,
    };
    let mut reader = DoorReader::new(&mock.sock, &key);
    assert!(
        matches!(verify(&mut reader, &target), Err(Stop::WrongPlace(_))),
        "a dispatch naming another place verified at the requested table"
    );
}
