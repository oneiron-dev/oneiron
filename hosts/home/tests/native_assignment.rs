#[path = "../src/native/assignment.rs"]
mod assignment;

use assignment::{DoorReader, Stop, Target, TaskReader, Verified, brief_digest, verify};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use host_home as _;
use host_node::door;
use pack_tasks::forms::{
    AssignArgs, Brief, BriefSeen, CreateArgs, Created, DispatchArgs, DispatchQuery, DispatchSeen,
    FinishArgs, Moved, NoteArgs, ReportArgs, ReviseArgs, Role, SteerArgs, TaskRef, TaskSeen,
    TaskState, TriesSeen,
};
use pack_tasks::verbs;
use proofs_host::{Build, Machine, Vault, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const TEST_PURPOSE: Purpose = Purpose::new("host.tests.native_assignment");

fn test_id(label: &[u8]) -> Id {
    Id::of(TEST_PURPOSE, &[label])
}

fn world_place(label: &[u8]) -> Place {
    Place::whole_world(test_id(label))
}

fn sample_brief(objective: &str) -> Brief {
    Brief {
        objective: objective.into(),
        intent: "verify assigned dispatch before claiming".into(),
        limits: vec!["never claim during verify".into()],
        read_first: vec!["src/native/assignment.rs".into()],
        done_means: vec!["cargo test -p host-home --test native_assignment".into()],
        ask_when: vec!["brief revision disagrees".into()],
    }
}

/// A text twin of `brief`: the same text in the same order with the field boundaries shifted
/// (the tail of the objective opens the intent, the limits move to the head of `read_first`).
/// A digest of the joined text collides.
fn shifted_twin(brief: &Brief) -> Brief {
    let (head, tail) = brief.objective.split_at(brief.objective.len() / 2);
    Brief {
        objective: head.into(),
        intent: format!("{tail}{}", brief.intent),
        limits: vec![],
        read_first: [brief.limits.clone(), brief.read_first.clone()].concat(),
        done_means: brief.done_means.clone(),
        ask_when: brief.ask_when.clone(),
    }
}

/// Every text of `brief` joined in field order, without separators.
fn joined_text(brief: &Brief) -> String {
    let lists = [
        &brief.limits,
        &brief.read_first,
        &brief.done_means,
        &brief.ask_when,
    ];
    let rest: String = lists.into_iter().flatten().map(String::as_str).collect();
    format!("{}{}{rest}", brief.objective, brief.intent)
}

fn make_machine() -> Machine {
    let copy = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .env_clear()
            .arg("make")
            .arg(copy.data())
            .arg(copy.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    copy
}

struct Home {
    child: Child,
    owner: PathBuf,
    seats: PathBuf,
}

impl Home {
    fn run_existing(copy: &Machine) -> Self {
        let owner = door::door_in(&copy.keys());
        let seats = copy.folder().join("seats");
        let child = Command::new(PROGRAM)
            .env_clear()
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while UnixStream::connect(&seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for the door"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Self {
            child,
            owner,
            seats,
        }
    }

    fn run(copy: &Machine) -> Self {
        let home = Self::run_existing(copy);
        home.install_tasks();
        home
    }

    fn install_tasks(&self) {
        let install = output_of(
            Command::new(PROGRAM)
                .env_clear()
                .args(["install", "tasks"])
                .env(door::DOOR_VAR, &self.owner),
        );
        assert!(install.status.success(), "install tasks: {install:?}");
        let out: Value = serde_json::from_slice(&install.stdout).unwrap();
        assert_eq!(out["answer"], "done", "{out}");
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(&self.owner, method, &params).unwrap()
    }

    fn owner_json(&self, verb: &str, args: Value) -> Value {
        let reply = self.ask("call", json!({"verb": verb, "args": args}));
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn owner_raw<A: Serialize, O: DeserializeOwned>(
        &self,
        verb: &str,
        place: Place,
        args: &A,
    ) -> O {
        let raw = hex::encode(&postcard::to_allocvec(args).unwrap());
        let reply = self.ask(
            "call",
            json!({"verb": verb, "place": place, "args_raw": raw}),
        );
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        let out_hex = reply["result"]["output_raw"].as_str().unwrap();
        postcard::from_bytes(&hex::decode_vec_any_case(out_hex).unwrap()).unwrap()
    }

    fn stop(mut self) {
        assert_eq!(self.ask("stop", json!({}))["result"]["stopping"], true);
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

struct Seat {
    id: Id,
    key: door::OwnKey,
}

impl Seat {
    fn enrol(home: &Home, copy: &Machine, label: &str) -> Self {
        let (id, person) = invite_agent(home, label);
        let holder = json!({"kind": "Person", "id": person});
        home.owner_json(
            "grant.give_role",
            json!({"holder": holder, "role": "member", "reach": "Vault"}),
        );
        enrol_agent_key(home, copy, label, id, person)
    }

    fn enrol_read_only_at(home: &Home, copy: &Machine, label: &str, place: Place) -> Self {
        let (id, person) = invite_agent(home, label);
        let holder = json!({"kind": "Person", "id": person});
        home.owner_json(
            "grant.give",
            json!({
                "holder": holder,
                "role": null,
                "powers": ["memory.read", "tasks.get", "tasks.brief"],
                "reach": {"At": place},
                "kind": "Ordinary",
                "line_maxima": {},
                "widens": null
            }),
        );
        enrol_agent_key(home, copy, label, id, person)
    }

    fn call_raw<A: Serialize, O: DeserializeOwned>(
        &self,
        home: &Home,
        verb: &str,
        place: Place,
        args: &A,
    ) -> O {
        let raw = hex::encode(&postcard::to_allocvec(args).unwrap());
        let req = json!({"verb": verb, "place": place, "args_raw": raw});
        let (reply, _) = door::call_as(&home.seats, &self.key, &req.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        let out_hex = reply["result"]["output_raw"].as_str().unwrap();
        postcard::from_bytes(&hex::decode_vec_any_case(out_hex).unwrap()).unwrap()
    }

    /// pack-tasks' own dispatch view of `task`: the suffix of `tasks.get` that a `DispatchQuery`
    /// opts in to (the view, then its length as four little-endian bytes).
    fn dispatch_seen(&self, home: &Home, place: Place, task: Id) -> Option<DispatchSeen> {
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let raw = hex::encode(&postcard::to_allocvec(&query).unwrap());
        let req = json!({"verb": verbs::GET.as_str(), "place": place, "args_raw": raw});
        let (reply, _) = door::call_as(&home.seats, &self.key, &req.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "dispatch view: {reply}");
        let out_hex = reply["result"]["output_raw"].as_str().unwrap();
        let bytes = hex::decode_vec_any_case(out_hex).unwrap();
        let (body, len) = bytes.split_last_chunk::<4>().unwrap();
        let start = body.len() - u32::from_le_bytes(*len) as usize;
        postcard::from_bytes(&body[start..]).unwrap()
    }
}

fn invite_agent(home: &Home, label: &str) -> (Id, Value) {
    let invited = home.owner_json(
        "people.invite",
        json!({
            "kind": "Agent",
            "label": label,
            "lasts": 86_400_000,
            "by_link": false,
            "asks_account": false
        }),
    );
    let person = invited["person"].clone();
    home.owner_json(
        "people.accept",
        json!({"invitation": invited["invitation"]}),
    );
    let id: Id = serde_json::from_value(person.clone()).unwrap();
    (id, person)
}

fn enrol_agent_key(home: &Home, copy: &Machine, label: &str, id: Id, person: Value) -> Seat {
    let status = home.ask("status", json!({}));
    home.owner_json(
        "machine.name_agent",
        json!({
            "agent": person,
            "machine": status["result"]["machine"],
            "moved_from": null
        }),
    );
    let key = door::OwnKey::make(&copy.folder().join(format!("key-{label}"))).unwrap();
    let person_id = serde_json::from_value(person).unwrap();
    let vault = serde_json::from_value(status["result"]["vault"].clone()).unwrap();
    enrol_key(home, json!(key.enrol_args(vault, person_id)), label);
    Seat { id, key }
}

fn enrol_key(home: &Home, args: Value, label: &str) {
    let call_name = format!("enrol {label}");
    let enrol = || {
        home.ask(
            "call",
            json!({"verb": "people.enrol_key", "args": args, "call": call_name}),
        )
    };
    let mut reply = enrol();
    if reply["result"]["answer"] == "held" {
        let open = home.owner_json("checkin.open_asks", Value::Null);
        let [one] = open.as_array().unwrap().as_slice() else {
            panic!("expected single enrolment hold: {open}");
        };
        home.owner_json(
            "checkin.answer",
            json!({
                "ask": one["ask"],
                "effect": one["effect"],
                "reply": "ApproveOnce",
                "proof": "ConfirmByHand"
            }),
        );
        let start = Instant::now();
        while reply["result"]["answer"] == "held" {
            assert!(start.elapsed() < Duration::from_secs(30), "enrol: {reply}");
            std::thread::sleep(Duration::from_millis(100));
            reply = enrol();
        }
    }
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
}

fn create_task(home: &Home, place: Place, line: &str, brief: Brief, waits_on: Vec<Id>) -> Id {
    let args = CreateArgs {
        brief,
        waits_on,
        ..CreateArgs::line(line)
    };
    let created: Created = home.owner_raw(verbs::CREATE.as_str(), place, &args);
    created.task
}

fn dispatch_task(home: &Home, place: Place, task: Id, to: Id) {
    let args = DispatchArgs {
        gives: vec![AssignArgs { task, to }],
    };
    let _: pack_tasks::forms::Dispatched = home.owner_raw(verbs::DISPATCH.as_str(), place, &args);
}

#[test]
fn native_assignment() {
    let copy = make_machine();
    let home = Home::run(&copy);
    let table = world_place(b"table-t");
    let sibling = world_place(b"table-u");
    let sub_place = Place {
        facet: Axis::One(test_id(b"sub-facet")),
        ..table
    };

    let builder_b = Seat::enrol(&home, &copy, "builder-b");
    let builder_c = Seat::enrol(&home, &copy, "builder-c");
    let read_only = Seat::enrol_read_only_at(&home, &copy, "builder-ro", table);

    // 1. Pre-claim ready dispatch succeeds and NEVER claims.
    let brief_v1 = sample_brief("bind brief v1");
    let (digest_v1, bytes_v1) = brief_digest(&brief_v1).unwrap();
    assert_eq!(digest_v1, file_hash(&bytes_v1));
    assert_eq!(postcard::from_bytes::<Brief>(&bytes_v1).unwrap(), brief_v1);

    let task = create_task(&home, table, "row one", brief_v1.clone(), vec![]);
    dispatch_task(&home, table, task, builder_b.id);

    let target = Target {
        table,
        task,
        builder: builder_b.id,
        revision: 1,
        digest: digest_v1,
        claimed_try: None,
    };
    let mut reader = DoorReader::new(&home.seats, &builder_b.key);
    let verified = verify(&mut reader, &target).expect("ready assigned dispatch verifies");
    assert_eq!(
        verified,
        Verified {
            table,
            task,
            builder: builder_b.id,
            revision: 1,
            digest: digest_v1,
            claimed_try: None,
            key: RowKey::by_id(TABLE_ENTITY, task),
            brief: brief_v1.clone(),
            brief_bytes: bytes_v1.clone(),
        }
    );

    // pack-tasks' own dispatch view of the task names the same revision and the same digest.
    let dispatch = builder_b
        .dispatch_seen(&home, table, task)
        .expect("pack-tasks dispatch view");
    assert_eq!((dispatch.task, dispatch.place), (task, table));
    assert_eq!((dispatch.revision, dispatch.digest), (1, digest_v1));

    let after_get: TaskSeen =
        builder_b.call_raw(&home, verbs::GET.as_str(), table, &TaskRef { task });
    let after_tries: TriesSeen =
        builder_b.call_raw(&home, verbs::TRIES.as_str(), table, &TaskRef { task });
    assert_eq!(after_get.state, TaskState::Assigned);
    assert_eq!(after_get.holder, None);
    assert_eq!(after_get.attempt, None);
    assert!(after_tries.tries.is_empty(), "verify must never claim");

    // 1b. The same enrolled builder key also verifies over the owner door socket.
    let mut owner_sock_reader = DoorReader::new(&home.owner, &builder_b.key);
    let via_owner_sock = verify(&mut owner_sock_reader, &target).expect("verify via owner socket");
    assert_eq!(via_owner_sock.digest, digest_v1);
    assert_eq!(via_owner_sock.brief_bytes, bytes_v1);

    // 1c. Read-only grant at table place T verifies without any write/claim power.
    let ro_task = create_task(&home, table, "read-only row", brief_v1.clone(), vec![]);
    dispatch_task(&home, table, ro_task, read_only.id);
    let mut ro_reader = DoorReader::new(&home.seats, &read_only.key);
    let ro_target = Target {
        task: ro_task,
        builder: read_only.id,
        ..target.clone()
    };
    assert!(verify(&mut ro_reader, &ro_target).is_ok());

    let ro_nested = create_task(&home, sub_place, "ro nested", brief_v1.clone(), vec![]);
    dispatch_task(&home, sub_place, ro_nested, read_only.id);
    assert!(matches!(
        verify(
            &mut ro_reader,
            &Target {
                task: ro_nested,
                ..ro_target
            }
        ),
        Err(Stop::WrongPlace(_))
    ));

    // 2. Wrong digest fails.
    let mut bad_digest = digest_v1;
    bad_digest[0] ^= 0xff;
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                digest: bad_digest,
                ..target.clone()
            }
        ),
        Err(Stop::DigestMismatch {
            expected: bad_digest,
            actual: digest_v1,
        })
    );
    let mut one_bit = digest_v1;
    one_bit[31] ^= 0x01;
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                digest: one_bit,
                ..target.clone()
            }
        ),
        Err(Stop::DigestMismatch {
            expected: one_bit,
            actual: digest_v1,
        })
    );

    // 2b. Post-claim target before any claim stops with WrongState.
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                claimed_try: Some(test_id(b"unclaimed-try")),
                ..target.clone()
            }
        ),
        Err(Stop::WrongState {
            expected: TaskState::Taken,
            actual: TaskState::Assigned,
        })
    );

    // 2c. Shifted-field text twin: the same line and the same joined text, other field boundaries.
    let twin = shifted_twin(&brief_v1);
    assert_ne!(twin, brief_v1);
    assert_eq!(joined_text(&twin), joined_text(&brief_v1));
    let (twin_digest, twin_bytes) = brief_digest(&twin).unwrap();
    assert_ne!(twin_bytes, bytes_v1);
    assert_ne!(twin_digest, digest_v1);
    let twin_task = create_task(&home, table, "row one", twin.clone(), vec![]);
    dispatch_task(&home, table, twin_task, builder_b.id);
    let twin_target = Target {
        task: twin_task,
        ..target.clone()
    };
    assert_eq!(
        verify(&mut reader, &twin_target),
        Err(Stop::DigestMismatch {
            expected: digest_v1,
            actual: twin_digest,
        })
    );
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                digest: twin_digest,
                ..target.clone()
            }
        ),
        Err(Stop::DigestMismatch {
            expected: twin_digest,
            actual: digest_v1,
        })
    );
    let twin_verified = verify(
        &mut reader,
        &Target {
            digest: twin_digest,
            ..twin_target
        },
    )
    .expect("the twin binds under its own digest only");
    assert_eq!(twin_verified.brief, twin);
    assert_eq!(twin_verified.brief_bytes, twin_bytes);

    // 3. After claim: pre-claim target stops; exact try_id passes; different try stops.
    let accepted_1: Moved =
        builder_b.call_raw(&home, verbs::ACCEPT.as_str(), table, &TaskRef { task });
    let try_1 = accepted_1.attempt.expect("first try id");
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongState {
            expected: TaskState::Assigned,
            actual: TaskState::Taken,
        })
    );
    let claimed_target_1 = Target {
        claimed_try: Some(try_1),
        ..target.clone()
    };
    let verified_claimed = verify(&mut reader, &claimed_target_1).expect("claimed try_1 verifies");
    assert_eq!(verified_claimed.claimed_try, Some(try_1));
    assert_eq!(verified_claimed.brief_bytes, bytes_v1);

    let tries_after_claimed: TriesSeen =
        builder_b.call_raw(&home, verbs::TRIES.as_str(), table, &TaskRef { task });
    assert_eq!(tries_after_claimed.tries.len(), 1);

    let _: Moved = builder_b.call_raw(
        &home,
        verbs::GIVE_BACK.as_str(),
        table,
        &NoteArgs::new(task, "handing back try 1"),
    );
    assert_eq!(
        verify(&mut reader, &claimed_target_1),
        Err(Stop::WrongState {
            expected: TaskState::Taken,
            actual: TaskState::Assigned,
        })
    );
    let accepted_2: Moved =
        builder_b.call_raw(&home, verbs::ACCEPT.as_str(), table, &TaskRef { task });
    let try_2 = accepted_2.attempt.expect("second try id");
    assert_ne!(try_1, try_2);

    assert_eq!(
        verify(&mut reader, &claimed_target_1),
        Err(Stop::TryMismatch {
            expected: try_1,
            actual: Some(try_2),
        })
    );
    let claimed_target_2 = Target {
        claimed_try: Some(try_2),
        ..target.clone()
    };
    assert!(verify(&mut reader, &claimed_target_2).is_ok());

    // 3b. A live try of the same builder on a sibling task with the same brief stands in for
    // neither task.
    let sibling_task = create_task(&home, table, "sibling row", brief_v1.clone(), vec![]);
    dispatch_task(&home, table, sibling_task, builder_b.id);
    let sibling_accepted: Moved = builder_b.call_raw(
        &home,
        verbs::ACCEPT.as_str(),
        table,
        &TaskRef { task: sibling_task },
    );
    let sibling_try = sibling_accepted.attempt.expect("sibling try id");
    assert_ne!(sibling_try, try_2);
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                claimed_try: Some(sibling_try),
                ..target.clone()
            }
        ),
        Err(Stop::TryMismatch {
            expected: sibling_try,
            actual: Some(try_2),
        })
    );
    let sibling_target = Target {
        task: sibling_task,
        ..claimed_target_2.clone()
    };
    assert_eq!(
        verify(&mut reader, &sibling_target),
        Err(Stop::TryMismatch {
            expected: try_2,
            actual: Some(sibling_try),
        })
    );
    assert!(
        verify(
            &mut reader,
            &Target {
                claimed_try: Some(sibling_try),
                ..sibling_target
            }
        )
        .is_ok()
    );
    let _: Moved = builder_b.call_raw(
        &home,
        verbs::GIVE_BACK.as_str(),
        table,
        &NoteArgs::new(sibling_task, "sibling try checked"),
    );

    // 4. Blocked state stops pre-claim and post-claim verify; Done state stops post-claim verify.
    let blocker = create_task(&home, table, "blocker", sample_brief("block"), vec![]);
    let _: Moved = builder_b.call_raw(
        &home,
        verbs::REPORT.as_str(),
        table,
        &ReportArgs {
            task,
            text: "waiting".into(),
            blocked_on: vec![blocker],
        },
    );
    assert_eq!(
        verify(&mut reader, &claimed_target_2),
        Err(Stop::WrongState {
            expected: TaskState::Taken,
            actual: TaskState::Blocked,
        })
    );
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongState {
            expected: TaskState::Assigned,
            actual: TaskState::Blocked,
        })
    );
    let _: Moved = builder_b.call_raw(
        &home,
        verbs::REPORT.as_str(),
        table,
        &ReportArgs {
            task,
            text: "resumed".into(),
            blocked_on: vec![],
        },
    );
    let _: Moved = builder_b.call_raw(
        &home,
        verbs::FINISH.as_str(),
        table,
        &FinishArgs {
            task,
            attempt: Some(try_2),
            result: "done".into(),
            behind: None,
            judged: None,
        },
    );
    assert_eq!(
        verify(&mut reader, &claimed_target_2),
        Err(Stop::WrongState {
            expected: TaskState::Taken,
            actual: TaskState::Done,
        })
    );

    // 5. Constant title + constant brief bytes across a revision bump must stop stale rev.
    let brief_a = sample_brief("stable body");
    let brief_b = sample_brief("intermediate body");
    let (digest_a, bytes_a) = brief_digest(&brief_a).unwrap();
    let (digest_b, _) = brief_digest(&brief_b).unwrap();
    let rev_task = create_task(&home, table, "same title", brief_a.clone(), vec![]);
    dispatch_task(&home, table, rev_task, builder_b.id);
    let _: pack_tasks::forms::Revised = home.owner_raw(
        verbs::REVISE.as_str(),
        table,
        &ReviseArgs {
            objective: Some(brief_b.objective.clone()),
            ..ReviseArgs::of(rev_task)
        },
    );
    let revised_3: pack_tasks::forms::Revised = home.owner_raw(
        verbs::REVISE.as_str(),
        table,
        &ReviseArgs {
            objective: Some(brief_a.objective.clone()),
            ..ReviseArgs::of(rev_task)
        },
    );
    assert_eq!(revised_3.revision, 3);
    let seen_rev3: TaskSeen = builder_b.call_raw(
        &home,
        verbs::GET.as_str(),
        table,
        &TaskRef { task: rev_task },
    );
    assert_eq!(seen_rev3.line, "same title");
    assert_eq!(seen_rev3.brief, Some(brief_a.clone()));

    let stale_rev1 = Target {
        table,
        task: rev_task,
        builder: builder_b.id,
        revision: 1,
        digest: digest_a,
        claimed_try: None,
    };
    assert_eq!(
        verify(&mut reader, &stale_rev1),
        Err(Stop::RevisionMismatch {
            expected: 1,
            numbered: 1,
            newest: 3,
        })
    );
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                revision: 2,
                digest: digest_b,
                ..stale_rev1.clone()
            }
        ),
        Err(Stop::RevisionMismatch {
            expected: 2,
            numbered: 2,
            newest: 3,
        })
    );
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                revision: 0,
                ..stale_rev1.clone()
            }
        ),
        Err(Stop::RevisionMismatch {
            expected: 0,
            numbered: 0,
            newest: 0,
        })
    );
    let direct_rev1 = reader
        .get_brief(table, rev_task, 1)
        .expect("direct DoorReader::get_brief for rev 1 succeeds");
    assert_eq!((direct_rev1.revision, direct_rev1.newest), (1, 3));
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                revision: 4,
                ..stale_rev1.clone()
            }
        ),
        Err(Stop::RevisionMismatch {
            expected: 4,
            numbered: 3,
            newest: 3,
        })
    );
    let current_rev3_target = Target {
        revision: 3,
        ..stale_rev1
    };
    let current_rev3 = verify(&mut reader, &current_rev3_target).expect("revision 3 matches");
    assert_eq!(current_rev3.brief_bytes, bytes_a);
    // pack-tasks gives revision 3 the digest of revision 1: only the revision tells them apart.
    let rev_dispatch = builder_b
        .dispatch_seen(&home, table, rev_task)
        .expect("pack-tasks dispatch view of the revised task");
    assert_eq!((rev_dispatch.revision, rev_dispatch.digest), (3, digest_a));

    // 5b. Post-claim revision bump with constant title + restored brief bytes stops stale rev.
    let rev_accepted: Moved = builder_b.call_raw(
        &home,
        verbs::ACCEPT.as_str(),
        table,
        &TaskRef { task: rev_task },
    );
    let rev_try = rev_accepted.attempt.expect("rev_task try");
    let _: pack_tasks::forms::Revised = home.owner_raw(
        verbs::REVISE.as_str(),
        table,
        &ReviseArgs {
            objective: Some(brief_b.objective.clone()),
            ..ReviseArgs::of(rev_task)
        },
    );
    let revised_5: pack_tasks::forms::Revised = home.owner_raw(
        verbs::REVISE.as_str(),
        table,
        &ReviseArgs {
            objective: Some(brief_a.objective.clone()),
            ..ReviseArgs::of(rev_task)
        },
    );
    assert_eq!(revised_5.revision, 5);
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                claimed_try: Some(rev_try),
                ..current_rev3_target.clone()
            }
        ),
        Err(Stop::RevisionMismatch {
            expected: 3,
            numbered: 3,
            newest: 5,
        })
    );
    let claimed_rev5 = verify(
        &mut reader,
        &Target {
            revision: 5,
            claimed_try: Some(rev_try),
            ..current_rev3_target
        },
    )
    .expect("claimed revision 5 matches");
    assert_eq!(claimed_rev5.brief_bytes, bytes_a);

    // 6. Wrong place: narrower sub-place, sibling facet, wider parent, and another world.
    let nested_task = create_task(&home, sub_place, "nested place", brief_v1.clone(), vec![]);
    dispatch_task(&home, sub_place, nested_task, builder_b.id);
    assert!(matches!(
        verify(
            &mut reader,
            &Target {
                task: nested_task,
                ..target.clone()
            }
        ),
        Err(Stop::WrongPlace(_))
    ));

    let other_facet = Place {
        facet: Axis::One(test_id(b"other-facet")),
        ..table
    };
    assert!(matches!(
        verify(
            &mut reader,
            &Target {
                table: other_facet,
                task: nested_task,
                ..target.clone()
            }
        ),
        Err(Stop::WrongPlace(_))
    ));

    let parent_task = create_task(&home, table, "parent place", brief_v1.clone(), vec![]);
    dispatch_task(&home, table, parent_task, builder_b.id);
    assert!(matches!(
        verify(
            &mut reader,
            &Target {
                table: sub_place,
                task: parent_task,
                ..target.clone()
            }
        ),
        Err(Stop::WrongPlace(_))
    ));

    let other_world_task = create_task(&home, sibling, "other world", brief_v1.clone(), vec![]);
    dispatch_task(&home, sibling, other_world_task, builder_b.id);
    let other_world_err = verify(
        &mut reader,
        &Target {
            task: other_world_task,
            ..target.clone()
        },
    )
    .unwrap_err();
    assert!(matches!(
        other_world_err,
        Stop::Door(ref d) if d.contains("tasks.no_such_task")
    ));

    // 6b. A task that binds at T stops when the target names the decoy place T_other.
    let parent_target = Target {
        task: parent_task,
        ..target.clone()
    };
    assert!(verify(&mut reader, &parent_target).is_ok());
    let decoy_place_err = verify(
        &mut reader,
        &Target {
            table: sibling,
            ..parent_target
        },
    )
    .unwrap_err();
    assert!(matches!(
        decoy_place_err,
        Stop::Door(ref d) if d.contains("tasks.no_such_task")
    ));

    // 7. Wrong assignee, Open state, Cancelled state, NotReady -> Ready, C-held task.
    let other_task = create_task(&home, table, "for C", brief_v1.clone(), vec![]);
    dispatch_task(&home, table, other_task, builder_c.id);
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                task: other_task,
                ..target.clone()
            }
        ),
        Err(Stop::WrongAssignee {
            expected: builder_b.id,
            actual: Some(builder_c.id),
        })
    );

    let open_task = create_task(&home, table, "unassigned", brief_v1.clone(), vec![]);
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                task: open_task,
                ..target.clone()
            }
        ),
        Err(Stop::WrongState {
            expected: TaskState::Assigned,
            actual: TaskState::Open,
        })
    );

    let cancelled_task = create_task(&home, table, "cancelled", brief_v1.clone(), vec![]);
    dispatch_task(&home, table, cancelled_task, builder_b.id);
    let _: Moved = home.owner_raw(
        verbs::CANCEL.as_str(),
        table,
        &NoteArgs::new(cancelled_task, "no longer needed"),
    );
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                task: cancelled_task,
                ..target.clone()
            }
        ),
        Err(Stop::WrongState {
            expected: TaskState::Assigned,
            actual: TaskState::Cancelled,
        })
    );

    let dep = create_task(&home, table, "dep", sample_brief("dep"), vec![]);
    let gated = create_task(&home, table, "gated", brief_v1.clone(), vec![dep]);
    dispatch_task(&home, table, gated, builder_b.id);
    let gated_target = Target {
        task: gated,
        ..target.clone()
    };
    assert_eq!(verify(&mut reader, &gated_target), Err(Stop::NotReady));
    let _: pack_tasks::forms::Steered = home.owner_raw(
        verbs::STEER.as_str(),
        table,
        &SteerArgs::Close {
            task: dep,
            reason: "dependency satisfied".into(),
        },
    );
    assert!(verify(&mut reader, &gated_target).is_ok());

    let c_accepted: Moved = builder_c.call_raw(
        &home,
        verbs::ACCEPT.as_str(),
        table,
        &TaskRef { task: other_task },
    );
    let c_try = c_accepted.attempt.expect("builder_c try");
    assert_eq!(
        verify(
            &mut reader,
            &Target {
                task: other_task,
                claimed_try: Some(c_try),
                ..target.clone()
            }
        ),
        Err(Stop::WrongAssignee {
            expected: builder_b.id,
            actual: Some(builder_c.id),
        })
    );

    // 7b. Reopened Done task stops as Open until re-dispatched, then verifies cleanly pre-claim.
    let _: pack_tasks::forms::Steered = home.owner_raw(
        verbs::STEER.as_str(),
        table,
        &SteerArgs::Reopen {
            task,
            left: "needs follow-up".into(),
        },
    );
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongState {
            expected: TaskState::Assigned,
            actual: TaskState::Open,
        })
    );
    assert_eq!(
        verify(&mut reader, &claimed_target_2),
        Err(Stop::WrongState {
            expected: TaskState::Taken,
            actual: TaskState::Open,
        })
    );
    dispatch_task(&home, table, task, builder_b.id);
    assert!(verify(&mut reader, &target).is_ok());

    // 8. Missing task and broken socket return typed door errors.
    let missing_err = verify(
        &mut reader,
        &Target {
            task: test_id(b"missing-task"),
            ..target.clone()
        },
    )
    .unwrap_err();
    assert!(matches!(
        missing_err,
        Stop::Door(ref d) if d.contains("tasks.no_such_task")
    ));

    let bad_door = copy.folder().join("no-such-door");
    let mut bad_reader = DoorReader::new(&bad_door, &builder_b.key);
    let io_err = verify(&mut bad_reader, &target).unwrap_err();
    assert!(matches!(io_err, Stop::Door(ref d) if d.contains("tasks.get")));

    home.stop();
}

#[test]
fn live_seats_door_stops_on_real_forked_task() {
    let table = world_place(b"fork-table");
    let brief = sample_brief("forked task brief");
    let (digest, _) = brief_digest(&brief).unwrap();

    let mut vault =
        Vault::open(Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()));
    vault.install(&pack_tasks::declaration());
    let owner_bea = vault.let_in("Bea", Some(table));
    let cal = vault.let_in("Cal", Some(table));
    let invite = core_gate::core_body::part_b::people::InviteArgs {
        kind: core_pack_api::decls::people::PersonKind::Human,
        label: "ForkBuilder".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: core_gate::core_body::part_b::people::Invited =
        vault.owner(core_gate::core_body::part_b::people::INVITE, &invite, table);
    let builder_person = invited.person;
    proofs_host::done(
        vault.owner_answer(
            core_gate::core_body::part_b::people::ACCEPT,
            &core_gate::core_body::part_b::people::InvitationArgs {
                invitation: invited.invitation,
            },
            table,
        ),
        &core_gate::core_body::part_b::people::ACCEPT,
    );
    vault.give(
        core_pack_api::decls::grant::Holder::person(builder_person),
        Some(core_pack_api::decls::grant::roles::MEMBER),
        &[],
        core_pack_api::decls::grant::Reach::At(table),
    );
    let vault_id = vault.host().gate().open_report().unwrap().vault;
    let builder_key = door::OwnKey::make(&vault.machine.folder().join("key-fork-builder")).unwrap();
    let enrol_ans = vault.owner_answer(
        core_gate::core_body::part_b::people::ENROL_KEY,
        &builder_key.enrol_args(vault_id, builder_person),
        table,
    );
    vault.done_or_confirmed(enrol_ans, &core_gate::core_body::part_b::people::ENROL_KEY);

    let created: Created = vault.done_by(
        Some(owner_bea.key),
        verbs::CREATE,
        &CreateArgs {
            brief: brief.clone(),
            ..CreateArgs::line("forked row")
        },
        table,
    );
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    second.reopen();
    let _: Moved = vault.done_by(
        Some(owner_bea.key),
        verbs::ASSIGN,
        &AssignArgs {
            task: created.task,
            to: builder_person.0,
        },
        table,
    );
    let _: Moved = second.done_by(
        Some(owner_bea.key),
        verbs::ASSIGN,
        &AssignArgs {
            task: created.task,
            to: cal.person.0,
        },
        table,
    );
    vault.exchange_with(&mut second);
    second.close();
    vault.close();

    let home = Home::run_existing(&vault.machine);
    let mut builder_reader = DoorReader::new(&home.seats, &builder_key);
    for claimed_try in [None, Some(test_id(b"fork-try"))] {
        let err = verify(
            &mut builder_reader,
            &Target {
                table,
                task: created.task,
                builder: builder_person.0,
                revision: 1,
                digest,
                claimed_try,
            },
        )
        .unwrap_err();
        let Stop::Forked { pair: Some((a, b)) } = err else {
            panic!("expected Forked stop, got {err:?}");
        };
        assert_eq!(
            BTreeSet::from([a, b]),
            BTreeSet::from([builder_person.0, cal.person.0])
        );
    }
    home.stop();
}

struct FakeReader {
    place: Place,
    task: TaskSeen,
    newest: BriefSeen,
    numbered: BriefSeen,
    brief_calls: Vec<(Place, Id, u32)>,
    fail_with: Option<String>,
}

impl TaskReader for FakeReader {
    fn get_task(&mut self, table: Place, _task: Id) -> Result<TaskSeen, String> {
        if let Some(msg) = self.fail_with.clone() {
            return Err(msg);
        }
        if table != self.place {
            return Err(format!(
                "wrong place: expected {table:?}, got {:?}",
                self.place
            ));
        }
        Ok(self.task.clone())
    }

    fn get_brief(&mut self, table: Place, task: Id, revision: u32) -> Result<BriefSeen, String> {
        self.brief_calls.push((table, task, revision));
        if revision == 0 {
            Ok(self.newest.clone())
        } else {
            Ok(self.numbered.clone())
        }
    }
}

fn fake_fixture() -> (Target, FakeReader) {
    let table = world_place(b"fake-table");
    let task_id = test_id(b"fake-task");
    let builder = test_id(b"fake-builder");
    let brief = sample_brief("fake brief");
    let (digest, _) = brief_digest(&brief).unwrap();
    let seen = TaskSeen {
        task: task_id,
        line: "fake line".into(),
        role: Role::Task,
        state: TaskState::Assigned,
        ready: true,
        parent: None,
        waits_on: vec![],
        due: None,
        type_ref: None,
        owner: Some(test_id(b"fake-owner")),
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
    let brief_seen = BriefSeen {
        task: task_id,
        revision: 2,
        newest: 2,
        brief,
        priority: None,
    };
    let target = Target {
        table,
        task: task_id,
        builder,
        revision: 2,
        digest,
        claimed_try: None,
    };
    let reader = FakeReader {
        place: table,
        task: seen,
        newest: brief_seen.clone(),
        numbered: brief_seen,
        brief_calls: vec![],
        fail_with: None,
    };
    (target, reader)
}

#[test]
fn fake_reader_covers_fork_invariants_and_read_tampering() {
    // 1. Happy path calls BOTH newest (0) and numbered (target.revision) brief reads.
    let (target, mut reader) = fake_fixture();
    let verified = verify(&mut reader, &target).expect("fake fixture verifies");
    assert_eq!(verified.revision, 2);
    assert_eq!(
        reader.brief_calls,
        vec![
            (target.table, target.task, 0),
            (target.table, target.task, 2),
        ]
    );

    // 2. Forked task stops both pre-claim and post-claim.
    let other = test_id(b"other-builder");
    let (target, mut reader) = fake_fixture();
    reader.task.state = TaskState::Forked;
    reader.task.assignee = None;
    reader.task.fork = Some((target.builder, other));
    let fork_err = verify(&mut reader, &target).unwrap_err();
    assert_eq!(
        fork_err,
        Stop::Forked {
            pair: Some((target.builder, other)),
        }
    );
    assert!(!fork_err.to_string().is_empty());

    let post_target = Target {
        claimed_try: Some(test_id(b"try-1")),
        ..target.clone()
    };
    assert_eq!(
        verify(&mut reader, &post_target),
        Err(Stop::Forked {
            pair: Some((target.builder, other)),
        })
    );

    // 3. Wrong place, wrong task id, reader String error.
    let (target, mut reader) = fake_fixture();
    let wrong_place = world_place(b"other-table");
    reader.place = wrong_place;
    assert!(matches!(
        verify(&mut reader, &target),
        Err(Stop::WrongPlace(_))
    ));

    let (target, mut reader) = fake_fixture();
    reader.fail_with = Some("injected read failure".into());
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::Read("injected read failure".into()))
    );

    let wrong_task = test_id(b"wrong-task");
    let (target, mut reader) = fake_fixture();
    reader.task.task = wrong_task;
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongTask {
            expected: target.task,
            actual: wrong_task,
        })
    );

    let (target, mut reader) = fake_fixture();
    reader.newest.task = wrong_task;
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongTask {
            expected: target.task,
            actual: wrong_task,
        })
    );

    let (target, mut reader) = fake_fixture();
    reader.numbered.task = wrong_task;
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongTask {
            expected: target.task,
            actual: wrong_task,
        })
    );

    // 4. Pre-claim stray holder and stray open try; post-claim wrong holder and missing attempt.
    let (target, mut reader) = fake_fixture();
    reader.task.holder = Some(target.builder);
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::WrongHolder {
            expected: None,
            actual: Some(target.builder),
        })
    );

    let stray_try = test_id(b"stray-try");
    let (target, mut reader) = fake_fixture();
    reader.task.attempt = Some(stray_try);
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::OpenTry { actual: stray_try })
    );

    let (target, mut reader) = fake_fixture();
    reader.task.state = TaskState::Taken;
    reader.task.holder = Some(other);
    reader.task.attempt = Some(stray_try);
    let post = Target {
        claimed_try: Some(stray_try),
        ..target.clone()
    };
    assert_eq!(
        verify(&mut reader, &post),
        Err(Stop::WrongHolder {
            expected: Some(target.builder),
            actual: Some(other),
        })
    );
    reader.task.holder = None;
    assert_eq!(
        verify(&mut reader, &post),
        Err(Stop::WrongHolder {
            expected: Some(target.builder),
            actual: None,
        })
    );
    reader.task.holder = Some(target.builder);
    reader.task.attempt = None;
    assert_eq!(
        verify(&mut reader, &post),
        Err(Stop::TryMismatch {
            expected: stray_try,
            actual: None,
        })
    );

    // 5. Concurrent revision bump or regression between newest read and numbered read.
    let (target, mut reader) = fake_fixture();
    reader.numbered.newest = 3;
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::RevisionMismatch {
            expected: 2,
            numbered: 2,
            newest: 3,
        })
    );
    let (target, mut reader) = fake_fixture();
    reader.numbered.newest = 1;
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::RevisionMismatch {
            expected: 2,
            numbered: 2,
            newest: 1,
        })
    );

    // 6. Omitted TaskSeen.brief still binds via both tasks.brief reads; mismatched brief stops.
    let (target, mut reader) = fake_fixture();
    reader.task.brief = None;
    assert!(verify(&mut reader, &target).is_ok());

    let altered = sample_brief("altered");
    let (altered_digest, _) = brief_digest(&altered).unwrap();

    let (target, mut reader) = fake_fixture();
    reader.numbered.brief = altered.clone();
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::DigestMismatch {
            expected: target.digest,
            actual: altered_digest,
        })
    );

    let (target, mut reader) = fake_fixture();
    reader.newest.brief = altered;
    assert_eq!(
        verify(&mut reader, &target),
        Err(Stop::DigestMismatch {
            expected: target.digest,
            actual: altered_digest,
        })
    );

    // 7. Every single-bit flip of the expected digest stops.
    let (target, mut reader) = fake_fixture();
    for bit in 0..256 {
        let mut flipped = target.digest;
        flipped[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(
            verify(
                &mut reader,
                &Target {
                    digest: flipped,
                    ..target.clone()
                }
            ),
            Err(Stop::DigestMismatch {
                expected: flipped,
                actual: target.digest,
            })
        );
    }
}

fn run_mock_door(
    call_reply: Value,
) -> (
    PathBuf,
    std::thread::JoinHandle<Vec<String>>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("mock-seats");
    let listener = UnixListener::bind(&sock).unwrap();
    let challenge = json!({
        "vault": null,
        "machine": test_id(b"mock-machine"),
        "nonce": vec![7u8; 32],
        "at": 1,
    });
    let handle = std::thread::spawn(move || {
        let mut methods = Vec::new();
        for incoming in listener.incoming() {
            let mut stream = incoming.unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            let method = req["method"].as_str().unwrap_or("").to_string();
            methods.push(method.clone());
            let reply = match method.as_str() {
                "beat" => json!({"jsonrpc": "2.0", "id": 1, "result": {"ok": true}}),
                "challenge" => json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "result": {"challenges": [{"challenge": challenge}]}
                }),
                "call" => {
                    writeln!(stream, "{call_reply}").unwrap();
                    stream.flush().unwrap();
                    break;
                }
                _ => json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "error": {"code": -32601, "message": "unexpected"}
                }),
            };
            writeln!(stream, "{reply}").unwrap();
            stream.flush().unwrap();
        }
        methods
    });
    (sock, handle, dir)
}

#[test]
fn door_reader_never_signs_acts_and_rejects_malformed_replies() {
    let key_dir = tempfile::tempdir().unwrap();
    let key = door::OwnKey::make(&key_dir.path().join("key")).unwrap();
    let (target, fixture) = fake_fixture();
    let base_receipt = |verb: &str, end: &str, changed: Value| {
        json!({
            "verb": verb,
            "end": end,
            "place": target.table,
            "changed": changed,
            "acts": [],
        })
    };

    // 1. gate.sign_this_first refuses immediately without requesting or submitting signed acts.
    let sign_first = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "error": {
            "code": 1,
            "message": "sign acts first",
            "data": {"word": door::SIGN_THIS_FIRST}
        }
    });
    let (sock, handle, _dir) = run_mock_door(sign_first);
    let mut reader = DoorReader::new(&sock, &key);
    let err = verify(&mut reader, &target).unwrap_err();
    let methods = handle.join().unwrap();
    assert!(matches!(
        err,
        Stop::Door(ref d) if d.contains(door::SIGN_THIS_FIRST)
    ));
    assert!(
        !methods
            .iter()
            .any(|m| m == "acts_to_sign" || m == "hand_signed_acts")
    );

    // 2. Trailing postcard bytes in output_raw are rejected.
    let mut trailing = postcard::to_allocvec(&fixture.task).unwrap();
    trailing.push(0x00);
    let trailing_reply = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "result": {
            "answer": "done",
            "output_raw": hex::encode(&trailing),
            "receipt": base_receipt("tasks.get", "Applied", json!([])),
        }
    });
    let (sock, handle, _dir) = run_mock_door(trailing_reply);
    let mut reader = DoorReader::new(&sock, &key);
    assert!(matches!(verify(&mut reader, &target), Err(Stop::Read(_))));
    let _ = handle.join().unwrap();

    // 3. Non-empty receipt.changed, wrong receipt.end, and wrong receipt.verb are rejected.
    let clean_raw = hex::encode(&postcard::to_allocvec(&fixture.task).unwrap());
    for receipt in [
        base_receipt(
            "tasks.get",
            "Applied",
            json!([{"table": "memory.entity", "key": [1]}]),
        ),
        base_receipt("tasks.get", "Held", json!([])),
        base_receipt("tasks.accept", "Applied", json!([])),
    ] {
        let reply = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "answer": "done",
                "output_raw": clean_raw,
                "receipt": receipt,
            }
        });
        let (sock, handle, _dir) = run_mock_door(reply);
        let mut reader = DoorReader::new(&sock, &key);
        assert!(matches!(verify(&mut reader, &target), Err(Stop::Read(_))));
        let _ = handle.join().unwrap();
    }

    // 4. DoorReader rejects tasks.get replies with mismatched row key.
    let mut bad_key_task = fixture.task.clone();
    bad_key_task.key = RowKey::by_id(TABLE_ENTITY, test_id(b"other-entity"));
    let reply = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "result": {
            "answer": "done",
            "output_raw": hex::encode(&postcard::to_allocvec(&bad_key_task).unwrap()),
            "receipt": base_receipt("tasks.get", "Applied", json!([])),
        }
    });
    let (sock, handle, _dir) = run_mock_door(reply);
    let mut reader = DoorReader::new(&sock, &key);
    assert!(matches!(verify(&mut reader, &target), Err(Stop::Read(_))));
    let _ = handle.join().unwrap();
}

fn enrol_seat_with_powers(
    home: &Home,
    copy: &Machine,
    label: &str,
    place: Place,
    powers: &[&str],
) -> Seat {
    let (id, person) = invite_agent(home, label);
    let holder = json!({"kind": "Person", "id": person});
    home.owner_json(
        "grant.give",
        json!({
            "holder": holder,
            "role": null,
            "powers": powers,
            "reach": {"At": place},
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null
        }),
    );
    enrol_agent_key(home, copy, label, id, person)
}

fn accept_as_seat(home: &Home, seat: &Seat, place: Place, task: Id, call_name: &str) -> Moved {
    let raw = hex::encode(&postcard::to_allocvec(&TaskRef { task }).unwrap());
    let req = json!({
        "verb": verbs::ACCEPT.as_str(),
        "place": place,
        "args_raw": raw,
        "call": call_name,
    });
    let (mut reply, _) = door::call_as(&home.seats, &seat.key, &req.to_string()).unwrap();
    if reply["result"]["answer"] == "held" {
        let open = home.owner_json("checkin.open_asks", Value::Null);
        let [one] = open.as_array().unwrap().as_slice() else {
            panic!("expected single accept hold: {open}");
        };
        home.owner_json(
            "checkin.answer",
            json!({
                "ask": one["ask"],
                "effect": one["effect"],
                "reply": "ApproveOnce",
                "proof": "ConfirmByHand"
            }),
        );
        let start = Instant::now();
        while reply["result"]["answer"] == "held" {
            assert!(start.elapsed() < Duration::from_secs(30), "accept: {reply}");
            std::thread::sleep(Duration::from_millis(50));
            reply = door::call_as(&home.seats, &seat.key, &req.to_string())
                .unwrap()
                .0;
        }
    }
    assert_eq!(reply["result"]["answer"], "done", "tasks.accept: {reply}");
    let out_hex = reply["result"]["output_raw"].as_str().unwrap();
    postcard::from_bytes(&hex::decode_vec_any_case(out_hex).unwrap()).unwrap()
}

fn encode_task_with_dispatch(task: &TaskSeen, dispatch: &Option<DispatchSeen>) -> String {
    let mut bytes = postcard::to_allocvec(task).unwrap();
    let view = postcard::to_allocvec(dispatch).unwrap();
    let len = u32::try_from(view.len()).unwrap();
    bytes.extend(view);
    bytes.extend(len.to_le_bytes());
    hex::encode(&bytes)
}

struct MockDoor {
    sock: PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<(Vec<String>, Vec<String>)>>,
    _dir: tempfile::TempDir,
}

impl MockDoor {
    fn start(replies: Vec<Value>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("mock-seats");
        let listener = UnixListener::bind(&sock).unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_thread = std::sync::Arc::clone(&stop);
        let mut queue = std::collections::VecDeque::from(replies);
        let challenge = json!({
            "vault": null,
            "machine": test_id(b"mock-machine"),
            "nonce": vec![7u8; 32],
            "at": 1,
        });
        let handle = std::thread::spawn(move || {
            let mut methods = Vec::new();
            let mut verbs = Vec::new();
            for incoming in listener.incoming() {
                if stop_thread.load(std::sync::atomic::Ordering::SeqCst) {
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
                let method = req["method"].as_str().unwrap_or("").to_string();
                methods.push(method.clone());
                let reply = match method.as_str() {
                    "beat" => json!({"jsonrpc": "2.0", "id": 1, "result": {"ok": true}}),
                    "challenge" => json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "result": {"challenges": [{"challenge": challenge}]}
                    }),
                    "call" => {
                        if let Some(verb) = req.pointer("/params/verb").and_then(Value::as_str) {
                            verbs.push(verb.to_string());
                        }
                        queue.pop_front().unwrap_or_else(|| {
                            json!({
                                "jsonrpc": "2.0",
                                "id": 1,
                                "error": {"code": -32601, "message": "unexpected extra call"}
                            })
                        })
                    }
                    _ => json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "error": {"code": -32601, "message": "unexpected"}
                    }),
                };
                let _ = writeln!(stream, "{reply}");
                let _ = stream.flush();
            }
            (methods, verbs)
        });
        Self {
            sock,
            stop,
            handle: Some(handle),
            _dir: dir,
        }
    }

    fn finish(mut self) -> (Vec<String>, Vec<String>) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = UnixStream::connect(&self.sock);
        self.handle.take().unwrap().join().unwrap()
    }
}

impl Drop for MockDoor {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = UnixStream::connect(&self.sock);
            let _ = handle.join();
        }
    }
}

#[test]
fn seat_without_memory_read_rejects_wrong_place_and_fails_closed() {
    let copy = make_machine();
    let home = Home::run(&copy);
    let table = world_place(b"table-no-mem-read");
    let sub_place = Place {
        facet: Axis::One(test_id(b"sub-facet-no-mem-read")),
        ..table
    };
    let other_facet = Place {
        facet: Axis::One(test_id(b"other-facet-no-mem-read")),
        ..table
    };

    let room_reply = home.ask(
        "call",
        json!({"verb": "scope.make_room", "place": table, "args": Value::Null}),
    );
    assert_eq!(
        room_reply["result"]["answer"], "done",
        "scope.make_room: {room_reply}"
    );
    let room = room_reply["result"]["output"].clone();

    let tasks_only = enrol_seat_with_powers(
        &home,
        &copy,
        "tasks-only",
        table,
        &["tasks.get", "tasks.brief"],
    );
    let tasks_claim = enrol_seat_with_powers(
        &home,
        &copy,
        "tasks-claim",
        table,
        &["tasks.get", "tasks.brief", "tasks.accept"],
    );
    for who in [tasks_only.id, tasks_claim.id] {
        let added = home.ask(
            "call",
            json!({
                "verb": "scope.add_to_room",
                "place": table,
                "args": {"room": room, "who": who, "history": "Full", "role": null}
            }),
        );
        assert_eq!(added["result"]["answer"], "done", "add_to_room: {added}");
    }

    // Pure grant.give seat (no room): tasks.get/brief at T, memory.read only at sub_place (not T).
    let (sub_read_id, sub_read_person) = invite_agent(&home, "tasks-at-t-mem-at-sub");
    let sub_read_holder = json!({"kind": "Person", "id": sub_read_person});
    for (powers, reach) in [
        (vec!["tasks.get", "tasks.brief"], table),
        (vec!["memory.read"], sub_place),
    ] {
        home.owner_json(
            "grant.give",
            json!({
                "holder": sub_read_holder,
                "role": null,
                "powers": powers,
                "reach": {"At": reach},
                "kind": "Ordinary",
                "line_maxima": {},
                "widens": null
            }),
        );
    }
    let sub_read_seat = enrol_agent_key(
        &home,
        &copy,
        "tasks-at-t-mem-at-sub",
        sub_read_id,
        sub_read_person,
    );

    let brief = sample_brief("verify place without memory.read");
    let (digest, brief_bytes) = brief_digest(&brief).unwrap();

    // Confirm neither seat holds memory.read at table T.
    let probe_key = RowKey::by_id(TABLE_ENTITY, test_id(b"probe-entity"));
    let read_row_req = json!({
        "verb": "memory.read_row",
        "place": table,
        "args_raw": hex::encode(&postcard::to_allocvec(&probe_key).unwrap()),
    });
    for seat in [&tasks_only, &sub_read_seat] {
        let (read_row_reply, _) =
            door::call_as(&home.seats, &seat.key, &read_row_req.to_string()).unwrap();
        assert_eq!(
            read_row_reply
                .pointer("/error/data/word")
                .and_then(Value::as_str),
            Some("grant.missing_power"),
            "seat must not hold memory.read at T: {read_row_reply}"
        );
    }

    // Pure grant.give seat verifying a sub_place task at T stops with WrongPlace (never Ok).
    let sub_read_task = create_task(&home, sub_place, "sub via grant", brief.clone(), vec![]);
    dispatch_task(&home, sub_place, sub_read_task, sub_read_seat.id);
    let mut sub_read_reader = DoorReader::new(&home.seats, &sub_read_seat.key);
    let sub_read_err = verify(
        &mut sub_read_reader,
        &Target {
            table,
            task: sub_read_task,
            builder: sub_read_seat.id,
            revision: 1,
            digest,
            claimed_try: None,
        },
    )
    .unwrap_err();
    assert!(
        matches!(sub_read_err, Stop::WrongPlace(_)),
        "expected Stop::WrongPlace for grant-only seat without memory.read at T, got {sub_read_err:?}"
    );
    let sub_read_assigned = create_task(&home, sub_place, "sub assign", brief.clone(), vec![]);
    let _: Moved = home.owner_raw(
        verbs::ASSIGN.as_str(),
        sub_place,
        &AssignArgs {
            task: sub_read_assigned,
            to: sub_read_seat.id,
        },
    );
    let sub_read_assign_err = verify(
        &mut sub_read_reader,
        &Target {
            table,
            task: sub_read_assigned,
            builder: sub_read_seat.id,
            revision: 1,
            digest,
            claimed_try: None,
        },
    )
    .unwrap_err();
    assert!(
        matches!(sub_read_assign_err, Stop::Door(ref d) if d.contains("grant.missing_power")),
        "expected fail-closed Door(grant.missing_power), got {sub_read_assign_err:?}"
    );

    // 1. Dispatched task at exact table T verifies cleanly without memory.read and without writing.
    let exact_task = create_task(&home, table, "exact place", brief.clone(), vec![]);
    dispatch_task(&home, table, exact_task, tasks_only.id);
    let exact_target = Target {
        table,
        task: exact_task,
        builder: tasks_only.id,
        revision: 1,
        digest,
        claimed_try: None,
    };
    let mut reader = DoorReader::new(&home.seats, &tasks_only.key);
    let verified = verify(&mut reader, &exact_target)
        .expect("dispatched task at exact place verifies without memory.read");
    assert_eq!(verified.table, table);
    assert_eq!(verified.task, exact_task);
    assert_eq!(verified.brief_bytes, brief_bytes);

    let exact_seen: TaskSeen =
        home.owner_raw(verbs::GET.as_str(), table, &TaskRef { task: exact_task });
    let exact_tries: TriesSeen =
        home.owner_raw(verbs::TRIES.as_str(), table, &TaskRef { task: exact_task });
    assert_eq!(exact_seen.state, TaskState::Assigned);
    assert_eq!(exact_seen.holder, None);
    assert_eq!(exact_seen.attempt, None);
    assert!(exact_tries.tries.is_empty(), "verify must never claim");

    // 2. Dispatched task at narrower sub_place verified with target.table = T stops with WrongPlace.
    let nested_task = create_task(
        &home,
        sub_place,
        "nested without mem",
        brief.clone(),
        vec![],
    );
    dispatch_task(&home, sub_place, nested_task, tasks_only.id);
    let nested_err = verify(
        &mut reader,
        &Target {
            task: nested_task,
            ..exact_target.clone()
        },
    )
    .unwrap_err();
    assert!(
        matches!(nested_err, Stop::WrongPlace(_)),
        "expected Stop::WrongPlace for sub_place task at T, got {nested_err:?}"
    );
    let nested_seen: TaskSeen = home.owner_raw(
        verbs::GET.as_str(),
        sub_place,
        &TaskRef { task: nested_task },
    );
    let nested_tries: TriesSeen = home.owner_raw(
        verbs::TRIES.as_str(),
        sub_place,
        &TaskRef { task: nested_task },
    );
    assert_eq!(nested_seen.state, TaskState::Assigned);
    assert!(nested_tries.tries.is_empty());

    // 3. Wider parent and sibling facet also fail with WrongPlace without memory.read.
    let parent_err = verify(
        &mut reader,
        &Target {
            table: sub_place,
            ..exact_target.clone()
        },
    )
    .unwrap_err();
    assert!(
        matches!(parent_err, Stop::WrongPlace(_)),
        "expected Stop::WrongPlace for wider parent task at sub_place, got {parent_err:?}"
    );

    let facet_err = verify(
        &mut reader,
        &Target {
            table: other_facet,
            task: nested_task,
            ..exact_target.clone()
        },
    )
    .unwrap_err();
    assert!(
        matches!(facet_err, Stop::WrongPlace(_)),
        "expected Stop::WrongPlace for sibling facet task, got {facet_err:?}"
    );

    // 4. Post-claim verification without memory.read accepts exact place and rejects sub_place.
    let mut claim_reader = DoorReader::new(&home.seats, &tasks_claim.key);
    let claimed_exact = create_task(&home, table, "claimed exact", brief.clone(), vec![]);
    dispatch_task(&home, table, claimed_exact, tasks_claim.id);
    let accepted_exact = accept_as_seat(&home, &tasks_claim, table, claimed_exact, "accept-exact");
    let exact_try = accepted_exact.attempt.expect("exact try id");
    assert!(
        verify(
            &mut claim_reader,
            &Target {
                table,
                task: claimed_exact,
                builder: tasks_claim.id,
                revision: 1,
                digest,
                claimed_try: Some(exact_try),
            }
        )
        .is_ok()
    );

    let claimed_nested = create_task(&home, sub_place, "claimed nested", brief.clone(), vec![]);
    dispatch_task(&home, sub_place, claimed_nested, tasks_claim.id);
    let accepted_nested = accept_as_seat(
        &home,
        &tasks_claim,
        sub_place,
        claimed_nested,
        "accept-nested",
    );
    let nested_try = accepted_nested.attempt.expect("nested try id");
    let claimed_nested_err = verify(
        &mut claim_reader,
        &Target {
            table,
            task: claimed_nested,
            builder: tasks_claim.id,
            revision: 1,
            digest,
            claimed_try: Some(nested_try),
        },
    )
    .unwrap_err();
    assert!(
        matches!(claimed_nested_err, Stop::WrongPlace(_)),
        "expected Stop::WrongPlace for claimed sub_place task, got {claimed_nested_err:?}"
    );

    // 5. Ordinary assignment (no dispatch view) without memory.read fails closed, never Ok.
    for (place, label) in [(sub_place, "assigned sub"), (table, "assigned exact")] {
        let assigned_only = create_task(&home, place, label, brief.clone(), vec![]);
        let _: Moved = home.owner_raw(
            verbs::ASSIGN.as_str(),
            place,
            &AssignArgs {
                task: assigned_only,
                to: tasks_only.id,
            },
        );
        let err = verify(
            &mut reader,
            &Target {
                task: assigned_only,
                ..exact_target.clone()
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, Stop::Door(ref d) if d.contains("grant.missing_power")),
            "expected fail-closed Door(grant.missing_power) for {label}, got {err:?}"
        );
    }

    home.stop();
}

#[test]
fn unconfirmed_place_fails_closed_on_missing_power_and_no_method() {
    let key_dir = tempfile::tempdir().unwrap();
    let key = door::OwnKey::make(&key_dir.path().join("key")).unwrap();
    let (target, fixture) = fake_fixture();
    let sub_place = Place {
        facet: Axis::One(test_id(b"mock-sub-facet")),
        ..target.table
    };
    let done_reply = |verb: &str, place: Place, output_raw: String| {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "answer": "done",
                "output_raw": output_raw,
                "receipt": {
                    "verb": verb,
                    "end": "Applied",
                    "place": place,
                    "changed": [],
                    "acts": [],
                }
            }
        })
    };
    let missing_power = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "error": {
            "code": 1,
            "message": "caller lacks memory.read",
            "data": {"word": "grant.missing_power"}
        }
    });
    let no_method = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "error": {
            "code": -32601,
            "message": "no method memory.read_row at the door"
        }
    });
    let plain_task_hex = hex::encode(&postcard::to_allocvec(&fixture.task).unwrap());
    let none_dispatch_hex = encode_task_with_dispatch(&fixture.task, &None);
    let none_row_hex = hex::encode(&postcard::to_allocvec(&Option::<u8>::None).unwrap());

    // 1. No dispatch view (None suffix or plain TaskSeen) + missing_power / no method / missing row
    //    must fail closed and never sign acts.
    for (task_hex, read_row_reply, expected_word) in [
        (
            none_dispatch_hex.clone(),
            missing_power.clone(),
            Some("grant.missing_power"),
        ),
        (
            none_dispatch_hex.clone(),
            no_method.clone(),
            Some("no method"),
        ),
        (
            plain_task_hex.clone(),
            missing_power,
            Some("grant.missing_power"),
        ),
        (plain_task_hex, no_method, Some("no method")),
        (
            none_dispatch_hex,
            done_reply("memory.read_row", target.table, none_row_hex),
            None,
        ),
    ] {
        let mock = MockDoor::start(vec![
            done_reply("tasks.get", target.table, task_hex),
            read_row_reply,
        ]);
        let mut reader = DoorReader::new(&mock.sock, &key);
        let err = verify(&mut reader, &target).unwrap_err();
        let (methods, verbs) = mock.finish();
        assert!(
            !methods
                .iter()
                .any(|m| m == "acts_to_sign" || m == "hand_signed_acts")
        );
        assert_eq!(verbs, vec!["tasks.get", "memory.read_row"]);
        match expected_word {
            Some(word) => assert!(
                matches!(err, Stop::Door(ref d) if d.contains(word)),
                "expected Stop::Door containing {word:?}, got {err:?}"
            ),
            None => assert!(
                matches!(err, Stop::Read(_)),
                "expected Stop::Read for missing entity row, got {err:?}"
            ),
        }
    }

    // 2. DispatchSeen naming sub_place stops immediately with WrongPlace (no memory.read_row).
    let sub_dispatch = DispatchSeen {
        task: target.task,
        place: sub_place,
        given: test_id(b"mock-given"),
        by: test_id(b"mock-owner"),
        to: target.builder,
        attempt: None,
        revision: target.revision,
        digest: target.digest,
        versions: vec![],
    };
    let mock = MockDoor::start(vec![done_reply(
        "tasks.get",
        target.table,
        encode_task_with_dispatch(&fixture.task, &Some(sub_dispatch.clone())),
    )]);
    let mut reader = DoorReader::new(&mock.sock, &key);
    assert!(matches!(
        verify(&mut reader, &target),
        Err(Stop::WrongPlace(_))
    ));
    let (methods, verbs) = mock.finish();
    assert_eq!(verbs, vec!["tasks.get"]);
    assert!(
        !methods
            .iter()
            .any(|m| m == "acts_to_sign" || m == "hand_signed_acts")
    );

    // 3. DispatchSeen naming another task id fails closed with Read.
    let bad_task_dispatch = DispatchSeen {
        task: test_id(b"other-dispatch-task"),
        place: target.table,
        ..sub_dispatch.clone()
    };
    let mock = MockDoor::start(vec![done_reply(
        "tasks.get",
        target.table,
        encode_task_with_dispatch(&fixture.task, &Some(bad_task_dispatch)),
    )]);
    let mut reader = DoorReader::new(&mock.sock, &key);
    assert!(matches!(verify(&mut reader, &target), Err(Stop::Read(_))));
    let _ = mock.finish();

    // 4. DispatchSeen naming target.table verifies without ever calling memory.read_row.
    let good_dispatch = DispatchSeen {
        place: target.table,
        ..sub_dispatch
    };
    let brief_newest_hex = hex::encode(&postcard::to_allocvec(&fixture.newest).unwrap());
    let brief_numbered_hex = hex::encode(&postcard::to_allocvec(&fixture.numbered).unwrap());
    let mock = MockDoor::start(vec![
        done_reply(
            "tasks.get",
            target.table,
            encode_task_with_dispatch(&fixture.task, &Some(good_dispatch)),
        ),
        done_reply("tasks.brief", target.table, brief_newest_hex),
        done_reply("tasks.brief", target.table, brief_numbered_hex),
    ]);
    let mut reader = DoorReader::new(&mock.sock, &key);
    let verified = verify(&mut reader, &target).expect("matching dispatch place verifies");
    assert_eq!(verified.table, target.table);
    assert_eq!(verified.task, target.task);
    let (methods, verbs) = mock.finish();
    assert_eq!(verbs, vec!["tasks.get", "tasks.brief", "tasks.brief"]);
    assert!(
        !methods
            .iter()
            .any(|m| m == "acts_to_sign" || m == "hand_signed_acts")
    );

    // 5. Malformed dispatch view suffixes (length mismatch, trailing bytes, zero-length body) fail closed.
    let task_bytes = postcard::to_allocvec(&fixture.task).unwrap();
    let mut bad_len = task_bytes.clone();
    bad_len.extend([0x00, 0x05, 0x00, 0x00, 0x00]);
    let mut trailing_inner = task_bytes.clone();
    trailing_inner.extend([0x00, 0x99, 0x02, 0x00, 0x00, 0x00]);
    let mut zero_len = task_bytes;
    zero_len.extend([0x00, 0x00, 0x00, 0x00]);
    for malformed in [bad_len, trailing_inner, zero_len] {
        let mock = MockDoor::start(vec![done_reply(
            "tasks.get",
            target.table,
            hex::encode(&malformed),
        )]);
        let mut reader = DoorReader::new(&mock.sock, &key);
        assert!(matches!(verify(&mut reader, &target), Err(Stop::Read(_))));
        let _ = mock.finish();
    }
}
