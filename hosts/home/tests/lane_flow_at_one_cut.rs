//! The lane's flow at one cut (row lane-flow-at-one-cut). The task and try records come from a
//! throwaway vault, read through the installed tasks pack and the Gate (`tasks.list` page by page,
//! then `tasks.tries`), with a refused start and a new take among them. `day_flow.snapshot` of
//! `tools/lane/day_flow.py` joins them with stage, machine, plan and commit observations at one
//! cut.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Moment, Place};
use host_home as _;
use pack_tasks::forms::{
    CreateArgs, Created, ListArgs, Moved, SteerArgs, Steered, TaskRef, TaskState, TasksSeen,
    TriesSeen, TryDisposition, TryEnd,
};
use pack_tasks::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault};
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Calls `day_flow.snapshot` on one case read from stdin: its `observations` as one fetch, or its
/// `reads` handed out by a zero-argument reader, one a call (the last one again once they run out).
/// Prints the flow and how many reads the reader was asked for.
const DRIVER: &str = r#"
import json, sys
sys.path.insert(0, sys.argv[1])
from day_flow import snapshot

case = json.load(sys.stdin)
reads, made = case.get("reads"), []

def reader():
    made.append(None)
    return reads[min(len(made), len(reads)) - 1]

flow = snapshot(case["place"], case["cut"], reader if reads else case["observations"])
json.dump({"flow": flow, "reads": len(made)}, sys.stdout)
"#;

const STAGES: [&str; 9] = [
    "design",
    "dependency",
    "tester",
    "reprove",
    "review",
    "build",
    "landing",
    "hand_check",
    "publish",
];
const MINUTE: u64 = 60_000;
/// The cut lies this many seconds after the last read of the vault.
const CUT_AFTER_THE_READS: u64 = 7_200;
/// How old, in seconds, a machine's or a plan's newest sample may be at the cut.
const MAX_AGE: u64 = 1_800;

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("host.tests.lane_flow"), &[b"project"]))
}

fn hex(id: Id) -> String {
    id.to_hex()
}

fn seconds(at: Moment) -> u64 {
    at.0 / 1000
}

fn open_task(vault: &mut Vault, line: &str) -> Id {
    let args = CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line(line)
    };
    let created: Created = vault.owner(verbs::CREATE, &args, project());
    created.task
}

fn take(vault: &mut Vault, seat: &LetIn, task: Id) -> Id {
    let moved: Moved = vault.done_by(Some(seat.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(moved.state, TaskState::Taken);
    moved.attempt.expect("a take answers its try")
}

/// Every page of `tasks.list` at the project, two tasks a page, each task as the lane reads it.
fn list_pages(vault: &mut Vault, gates: &[Id]) -> Vec<Value> {
    let mut pages = Vec::new();
    let mut after = None;
    loop {
        let args = ListArgs {
            count: 2,
            after,
            ..ListArgs::default()
        };
        let seen: TasksSeen = vault.owner(verbs::LIST, &args, project());
        let tasks: Vec<Value> = seen
            .tasks
            .iter()
            .map(|(_, task)| {
                let gate = gates.contains(&task.task);
                json!({"task": hex(task.task), "attempt": task.attempt.map(hex), "gate": gate})
            })
            .collect();
        pages.push(json!({
            "version": 1, "after": after.map(hex), "next": seen.next.map(hex), "more": seen.more,
            "unreadable": seen.unreadable, "tasks": tasks
        }));
        if !seen.more {
            return pages;
        }
        assert!(pages.len() < 8, "the walk comes to its last page");
        after = seen.next;
    }
}

/// `tasks.tries` of one task, and each try as the lane reads it: when it began and when it ended.
fn tries_of(vault: &mut Vault, task: Id) -> (TriesSeen, Vec<Value>) {
    let seen: TriesSeen = vault.owner(verbs::TRIES, &TaskRef { task }, project());
    let records = seen
        .tries
        .iter()
        .map(|one| {
            let ended = one.ended.as_ref().and_then(|end| end.at).map(seconds);
            json!({
                "task": hex(task), "attempt": hex(one.attempt),
                "at": seconds(one.at), "ended": ended
            })
        })
        .collect();
    (seen, records)
}

/// `day_flow.snapshot` on one case: the flow, and how many reads its reader was asked for.
fn snapshot(case: &Value) -> (Value, u64) {
    let lane = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane");
    let mut python = Command::new("python3")
        .args(["-I", "-c", DRIVER])
        .arg(lane)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("python3 starts");
    let mut input = python.stdin.take().expect("its stdin");
    input
        .write_all(case.to_string().as_bytes())
        .expect("the case is handed over");
    drop(input);
    let out = python.wait_with_output().expect("python3 ends");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "day_flow.snapshot failed: {said}");
    let answer: Value = serde_json::from_slice(&out.stdout).expect("the flow is JSON");
    (
        answer["flow"].clone(),
        answer["reads"].as_u64().expect("a count of reads"),
    )
}

/// The nine stage entries: `changed` as given, every other one quiet (no subject, no count).
fn nine(changed: Vec<(&str, Value)>) -> Value {
    let mut all = Map::new();
    for stage in STAGES {
        let quiet = json!({
            "waiting": 0, "running": 0, "done": 0, "oldest": null, "subjects": [], "responsible": {}
        });
        all.insert(stage.to_string(), quiet);
    }
    for (stage, entry) in changed {
        all.insert(stage.to_string(), entry);
    }
    Value::Object(all)
}

fn sorted(mut subjects: Vec<String>) -> Vec<String> {
    subjects.sort();
    subjects
}

/// The walk did not close: nothing is counted from part of it.
fn assert_incomplete(flow: &Value, why: &str) {
    assert_eq!(flow["coverage"]["tasks"], json!(false), "{why}");
    assert_eq!(flow["stages"], json!({}), "{why}: no stage name, no count");
    assert_eq!(flow["gate"], json!({}), "{why}: no stage name, no count");
}

#[test]
fn lane_piece() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let first = vault.let_in("Seat 1", Some(project()));
    let second = vault.let_in("Seat 2", Some(project()));
    let moved = open_task(&mut vault, "carry the lane change");
    let gated = open_task(&mut vault, "hold the gate row");
    let idle = open_task(&mut vault, "wait for a hand");
    let shipped = open_task(&mut vault, "ship the hand check");

    // A refused start gives its try back; minutes later another seat takes the task anew.
    let refused = take(&mut vault, &first, moved);
    vault.machine.later(10 * MINUTE);
    let refusal = SteerArgs::DisposeTry {
        task: moved,
        attempt: refused,
        kind: TryDisposition::RefusedStart,
        reason: "no model started".into(),
    };
    let released: Steered = vault.owner(verbs::STEER, &refusal, project());
    assert_eq!(
        released.state,
        TaskState::Open,
        "the refused start gave its try back"
    );
    vault.machine.later(5 * MINUTE);
    let current = take(&mut vault, &second, moved);
    let gate_try = take(&mut vault, &first, gated);
    let ship_try = take(&mut vault, &second, shipped);

    // The real records, read through the Gate.
    let pages = list_pages(&mut vault, &[gated, shipped]);
    assert!(
        pages.len() > 1,
        "two tasks a page: the walk follows the cursor"
    );
    let listed: Vec<&Value> = pages
        .iter()
        .flat_map(|page| page["tasks"].as_array().expect("its tasks"))
        .collect();
    assert_eq!(listed.len(), 4);
    let row = listed
        .iter()
        .find(|row| row["task"] == hex(moved))
        .expect("the moved task is listed");
    assert_eq!(
        row["attempt"],
        json!(hex(current)),
        "the list names the new take as current"
    );
    let (seen, mut tries) = tries_of(&mut vault, moved);
    assert_eq!(seen.tries.len(), 2, "the refused try and the new take");
    let gone = seen
        .tries
        .iter()
        .find(|one| one.attempt == refused)
        .expect("the refused try");
    assert_eq!(
        gone.ended.as_ref().map(|end| end.how),
        Some(TryEnd::GivenBack)
    );
    let disposed = seen.dispositions.iter().find(|one| one.attempt == refused);
    assert_eq!(
        disposed.map(|one| one.kind),
        Some(TryDisposition::RefusedStart)
    );
    assert!(
        seen.tries
            .iter()
            .any(|one| one.attempt == current && one.ended.is_none())
    );
    for task in [gated, idle, shipped] {
        tries.extend(tries_of(&mut vault, task).1);
    }
    let gate_began = seconds(tries_of(&mut vault, gated).0.tries[0].at);
    let cut = vault.now() / 1000 + CUT_AFTER_THE_READS;

    let place = hex(project().world);
    let (moved, refused, current) = (hex(moved), hex(refused), hex(current));
    let (gated, gate_try, idle, shipped, ship_try) = (
        hex(gated),
        hex(gate_try),
        hex(idle),
        hex(shipped),
        hex(ship_try),
    );
    let observed = json!({
        "place": place, "version": 7, "end_version": 7, "max_age": MAX_AGE,
        "pages": pages,
        "tries": tries,
        "stages": [
            // The refused start's try is no current attempt: nothing said of it is counted.
            {"task": moved, "attempt": refused, "version": 1,
             "stage": "build", "state": "running", "since": null, "who": "seat 1"},
            // The new take moved from build to review before the cut, and to landing after it.
            {"task": moved, "attempt": current, "version": 1,
             "stage": "build", "state": "running", "since": cut - 3000, "who": "builder"},
            {"task": moved, "attempt": current, "version": 2,
             "stage": "build", "state": "done", "since": cut - 1500, "who": "builder"},
            {"task": moved, "attempt": current, "version": 3,
             "stage": "review", "state": "waiting", "since": cut - 1500, "who": "reviewer"},
            {"task": moved, "attempt": current, "version": 4,
             "stage": "landing", "state": "running", "since": cut + 60, "who": "lander"},
            // Another place's record, however new, is not this place's.
            {"place": "another place", "task": moved, "attempt": current, "version": 9,
             "stage": "publish", "state": "running", "since": cut - 10, "who": "elsewhere"},
            // No `since`: it waits from its try's start.
            {"task": gated, "attempt": gate_try, "version": 1,
             "stage": "design", "state": "waiting", "since": null, "who": "designer"},
            // A task no one took stands as itself.
            {"task": idle, "attempt": null, "version": 1,
             "stage": "design", "state": "waiting", "since": cut - 120, "who": "planner"},
            // Tester done on the window's open end (not counted), reprove on the cut (counted).
            {"task": shipped, "attempt": ship_try, "version": 1,
             "stage": "tester", "state": "done", "since": cut - 3600, "who": "tester"},
            {"task": shipped, "attempt": ship_try, "version": 2,
             "stage": "reprove", "state": "done", "since": cut, "who": "prover"},
            {"task": shipped, "attempt": ship_try, "version": 3,
             "stage": "hand_check", "state": "running", "since": cut, "who": "checker"}
        ],
        // One build of the new take: a hand-in, its duplicate, its replay and its receipt.
        "handins": [
            {"task": moved, "attempt": current, "at": cut - 1500},
            {"task": moved, "attempt": current, "at": cut - 1500},
            {"task": moved, "attempt": current, "at": cut - 1400}
        ],
        "receipts": [
            {"task": moved, "attempt": current, "at": cut - 1490, "stage": "build"},
            {"task": shipped, "attempt": ship_try, "at": cut, "stage": "reprove"},
            {"task": shipped, "attempt": ship_try, "at": cut, "stage": "reprove"}
        ],
        "machines": [
            {"machine": "m1", "version": 1, "at": cut - 300, "load": 12.0, "cores": 16,
             "memory": 0, "disk": 0.5, "jobs": {"build": 2, "test": 0}, "compilers": ["rustc"],
             "lease": "row a", "credit": 0},
            // The same moment again, corrected.
            {"machine": "m1", "version": 2, "at": cut - 300, "load": 4.0, "cores": 16,
             "memory": 0, "disk": 0.5, "jobs": {"build": 1, "test": 0}, "compilers": ["rustc"],
             "lease": "row a", "credit": 0},
            {"machine": "m1", "version": 1, "at": cut + 10, "load": 99.0, "cores": 16},
            // Measured nothing but its cores.
            {"machine": "m2", "version": 1, "at": cut - 60, "cores": 8},
            // Older than MAX_AGE at the cut.
            {"machine": "m3", "version": 1, "at": cut - 4000, "load": 2.0, "cores": 2,
             "memory": 10, "credit": 5},
            {"place": "another place", "machine": "m9", "version": 1, "at": cut - 10,
             "load": 1.0, "cores": 1}
        ],
        "plans": [
            {"plan": "one point", "period": "2026-12", "version": 1, "at": cut - 600, "used": 40},
            {"plan": "steady", "period": "2026-12", "version": 1, "at": cut - 2700, "used": 10},
            {"plan": "steady", "period": "2026-12", "version": 1, "at": cut - 900, "used": 99},
            {"plan": "steady", "period": "2026-12", "version": 2, "at": cut - 900, "used": 46},
            {"plan": "reset", "period": "2026-11", "version": 1, "at": cut - 3000, "used": 900},
            {"plan": "reset", "period": "2026-12", "version": 1, "at": cut - 100, "used": 5},
            {"plan": "stale", "period": "2026-12", "version": 1, "at": cut - 2400, "used": 7}
        ],
        "first_parent": ["c1", "c2", "c3", "c4", "c5"],
        "published": "c3"
    });
    let case =
        |observations: &Value| json!({"place": place, "cut": cut, "observations": observations});

    let (flow, _) = snapshot(&case(&observed));
    assert_eq!(flow["coverage"]["tasks"], json!(true));

    // Cut consistency: the moved attempt stands in review alone; the refused try stands nowhere.
    let stages = flow["stages"].as_object().expect("the nine stages");
    let standing = |id: &str| {
        let holds = |entry: &&Value| entry["subjects"].as_array().unwrap().contains(&json!(id));
        stages.values().filter(holds).count()
    };
    assert_eq!(
        standing(&current),
        1,
        "the moved attempt is counted in one stage"
    );
    assert_eq!(
        standing(&refused),
        0,
        "the refused start is no current attempt"
    );
    let waits = json!({gate_try.as_str(): "designer", idle.as_str(): "planner"});
    let design = json!({
        "waiting": 2, "running": 0, "done": 0, "oldest": cut - gate_began,
        "subjects": sorted(vec![gate_try.clone(), idle.clone()]), "responsible": waits
    });
    let review = json!({
        "waiting": 1, "running": 0, "done": 0, "oldest": 1500,
        "subjects": [current], "responsible": {current.as_str(): "reviewer"}
    });
    // Trailing hour: five records of one build count once; reprove on the cut counts, tester an
    // hour before it does not.
    let built = json!({
        "waiting": 0, "running": 0, "done": 1, "oldest": null, "subjects": [], "responsible": {}
    });
    let reproved = built.clone();
    let checking = json!({
        "waiting": 0, "running": 1, "done": 0, "oldest": null, "subjects": [ship_try],
        "responsible": {}
    });
    let expected = nine(vec![
        ("design", design),
        ("review", review),
        ("build", built),
        ("reprove", reproved.clone()),
        ("hand_check", checking.clone()),
    ]);
    assert_eq!(flow["stages"], expected);
    let gate_design = json!({
        "waiting": 1, "running": 0, "done": 0, "oldest": cut - gate_began,
        "subjects": [gate_try], "responsible": {gate_try.as_str(): "designer"}
    });
    let gate = nine(vec![
        ("design", gate_design),
        ("reprove", reproved),
        ("hand_check", checking),
    ]);
    assert_eq!(flow["gate"], gate, "the gate counts its gate tasks alone");

    // Missing is not zero: a measured 0 stays 0, a measure not taken or too old is null.
    let machines = &flow["machines"];
    assert_eq!(
        machines["m1"]["load_per_core"].as_f64(),
        Some(0.25),
        "the corrected sample"
    );
    assert_eq!(
        (&machines["m1"]["memory"], &machines["m1"]["credit"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(machines["m1"]["jobs"], json!({"build": 1, "test": 0}));
    for measure in [
        "load_per_core",
        "memory",
        "disk",
        "jobs",
        "compilers",
        "lease",
        "credit",
    ] {
        assert!(
            machines["m2"][measure].is_null(),
            "m2 never measured {measure}"
        );
        assert!(
            machines["m3"][measure].is_null(),
            "m3's {measure} is older than MAX_AGE"
        );
    }
    assert!(machines.get("m9").is_none(), "another place's machine");

    // A single point and a period reset give no slope; an old plan is left out of usage.
    let usage = json!({
        "one point": {"used": 40, "slope": null},
        "steady": {"used": 46, "slope": 72.0},
        "reset": {"used": 5, "slope": null}
    });
    assert_eq!(flow["usage"], usage);
    assert_eq!(
        flow["unpublished"],
        json!(2),
        "c4 and c5 are past the published c3"
    );

    // A reader is read again until its fence holds; pages come in any order, a repeated page once.
    let mut moving = observed.clone();
    moving["end_version"] = json!(8);
    let reads = json!({"place": place, "cut": cut, "reads": [moving, observed]});
    assert_eq!(
        snapshot(&reads),
        (flow.clone(), 2),
        "the second read's fence held"
    );
    let mut shuffled = observed.clone();
    shuffled["pages"].as_array_mut().unwrap().reverse();
    let again = shuffled["pages"][0].clone();
    shuffled["pages"].as_array_mut().unwrap().push(again);
    assert_eq!(snapshot(&case(&shuffled)).0, flow, "the same walk");

    // An incomplete walk counts nothing.
    let last = pages.len() - 1;
    let mut missing = observed.clone();
    missing["pages"].as_array_mut().unwrap().remove(last);
    let mut unreadable = observed.clone();
    unreadable["pages"][0]["unreadable"] = json!(1);
    let mut versions = observed.clone();
    versions["pages"][last]["version"] = json!(2);
    let mut broken = observed.clone();
    let nowhere = hex(Id::of(
        Purpose::new("host.tests.lane_flow"),
        &[b"no such cursor"],
    ));
    broken["pages"][last]["after"] = json!(nowhere);
    for (observations, why) in [
        (missing, "a missing page"),
        (unreadable, "an unreadable page"),
        (versions, "pages of different versions"),
        (broken, "a broken cursor chain"),
    ] {
        let (part, _) = snapshot(&case(&observations));
        assert_incomplete(&part, why);
        assert_eq!(
            (&part["machines"], &part["usage"]),
            (&flow["machines"], &flow["usage"]),
            "{why}"
        );
    }
    let mut elsewhere = observed.clone();
    elsewhere["place"] = json!("another place");
    assert_incomplete(&snapshot(&case(&moving)).0, "one fetch whose fence moved");
    assert_incomplete(&snapshot(&case(&elsewhere)).0, "one fetch of another place");
    let never = json!({"place": place, "cut": cut, "reads": [moving]});
    let (unsettled, asked) = snapshot(&never);
    assert_incomplete(&unsettled, "a fence that does not settle");
    assert!(asked > 1, "the reader was asked again");
}
