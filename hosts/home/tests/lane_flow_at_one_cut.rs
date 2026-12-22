//! The lane's flow at one cut, `tools/lane/day_flow.py`: each current attempt stands in one stage, what was not
//! measured is null and not zero, and nothing is counted out of a walk that is not whole.
use proofs_host::stage::Stage;
use serde_json::{Value, json};

const CUT: u64 = 1_800_000_000;

fn snapshot(tool: &mut Stage, observations: &Value) -> Value {
    tool.ask("day_flow", "snapshot", json!(["p", CUT, observations]))
        .unwrap()
}

fn stands(
    task: &str,
    attempt: Value,
    version: u32,
    stage: &str,
    state: &str,
    since: Value,
) -> Value {
    json!({"task": task, "attempt": attempt, "version": version, "stage": stage, "state": state, "since": since, "who": format!("{stage}er")})
}

/// Two pages of a walk: a task whose first try was refused, a gate nobody noted a start for, one that nobody took, and
/// one that went through three stages.
fn observed() -> Value {
    let task = |task: &str, attempt: Value| json!({"task": task, "attempt": attempt, "gate": task == "gate" || task == "shipped"});
    let page = |after: Value, next: Value, tasks: [Value; 2]| json!({"version": 1, "after": after, "more": !next.is_null(), "next": next, "unreadable": 0, "tasks": tasks});
    let try_ = |task: &str, attempt: &str, at: u64, ended: Value| json!({"task": task, "attempt": attempt, "at": at, "ended": ended});
    let sample = |machine: &str, version: u32, at: u64, more: Value| {
        proofs_host::program::with(
            &json!({"machine": machine, "version": version, "at": at}),
            more,
        )
    };
    let plan = |plan: &str, period: &str, at: u64, used: u32| json!({"plan": plan, "period": period, "version": 1, "at": at, "used": used});
    let handin = |at: u64| json!({"task": "moved", "attempt": "new", "at": at});
    json!({"place": "p", "version": 7, "end_version": 7, "max_age": 1800,
        "pages": [page(Value::Null, json!("gate"), [task("moved", json!("new")), task("gate", json!("gate-try"))]), page(json!("gate"), Value::Null, [task("idle", Value::Null), task("shipped", json!("ship"))])],
        "tries": [try_("moved", "refused", CUT - 9000, json!(CUT - 8000)), try_("moved", "new", CUT - 7000, Value::Null), try_("gate", "gate-try", CUT - 6000, Value::Null), try_("shipped", "ship", CUT - 5000, Value::Null)],
        "stages": [
            stands("moved", json!("refused"), 1, "build", "running", Value::Null),
            stands("moved", json!("new"), 1, "build", "running", json!(CUT - 3000)),
            stands("moved", json!("new"), 2, "build", "done", json!(CUT - 1500)),
            stands("moved", json!("new"), 3, "review", "waiting", json!(CUT - 1500)),
            stands("moved", json!("new"), 4, "landing", "running", json!(CUT + 60)),
            stands("gate", json!("gate-try"), 1, "design", "waiting", Value::Null),
            stands("idle", Value::Null, 1, "design", "waiting", json!(CUT - 120)),
            stands("shipped", json!("ship"), 1, "tester", "done", json!(CUT - 3600)),
            stands("shipped", json!("ship"), 2, "reprove", "done", json!(CUT)),
            stands("shipped", json!("ship"), 3, "hand_check", "running", json!(CUT))],
        "handins": [handin(CUT - 1500), handin(CUT - 1500), handin(CUT - 1400)],
        "receipts": [{"task": "moved", "attempt": "new", "at": CUT - 1490, "stage": "build"}],
        "machines": [sample("m1", 1, CUT - 300, json!({"load": 12.0, "cores": 16, "memory": 0})), sample("m1", 2, CUT - 300, json!({"load": 4.0, "cores": 16, "memory": 0})),
            sample("m1", 1, CUT + 10, json!({"load": 99.0, "cores": 16})), sample("m2", 1, CUT - 60, json!({"cores": 8})), sample("m3", 1, CUT - 4000, json!({"load": 2.0, "cores": 2, "memory": 10})),
            sample("m9", 1, CUT - 10, json!({"place": "another", "load": 1.0, "cores": 1}))],
        "plans": [plan("one point", "12", CUT - 600, 40), plan("steady", "12", CUT - 2700, 10), plan("steady", "12", CUT - 900, 46), plan("reset", "11", CUT - 3000, 900), plan("reset", "12", CUT - 100, 5), plan("stale", "12", CUT - 2400, 7)],
        "first_parent": ["c1", "c2", "c3", "c4", "c5"], "published": "c3"})
}

#[test]
fn lane_piece() {
    let mut tool = Stage::at("tools/lane");
    let observed = observed();
    let flow = snapshot(&mut tool, &observed);
    let counted = |group: &str| {
        let stages = flow[group].as_object().unwrap().iter();
        let some = stages.filter(|(_, stage)| stage["subjects"] != json!([]) || stage["done"] != 0);
        some.map(|(name, stage)| {
            (
                name.clone(),
                json!([
                    stage["waiting"],
                    stage["running"],
                    stage["done"],
                    stage["oldest"],
                    stage["subjects"]
                ]),
            )
        })
        .collect::<serde_json::Map<_, _>>()
    };
    // Five records of one build are one; done on the cut counts, an hour before it does not.
    let stages = json!({"design": [2, 0, 0, 6000, ["gate-try", "idle"]], "build": [0, 0, 1, null, []], "review": [1, 0, 0, 1500, ["new"]],
        "reprove": [0, 0, 1, null, []], "hand_check": [0, 1, 0, null, ["ship"]]});
    assert_eq!(json!(counted("stages")), stages);
    let gate = json!({"design": [1, 0, 0, 6000, ["gate-try"]], "reprove": [0, 0, 1, null, []], "hand_check": [0, 1, 0, null, ["ship"]]});
    assert_eq!(json!(counted("gate")), gate);
    assert_eq!(
        flow["stages"]["design"]["responsible"],
        json!({"gate-try": "designer", "idle": "designer"})
    );

    let machine = |name: &str| {
        json!([
            flow["machines"][name]["load_per_core"],
            flow["machines"][name]["memory"]
        ])
    };
    assert_eq!(
        [machine("m1"), machine("m2"), machine("m3")],
        [json!([0.25, 0]), json!([null, null]), json!([null, null])]
    );
    assert!(flow["machines"].get("m9").is_none(), "another place's");
    assert_eq!(
        flow["usage"],
        json!({"one point": {"used": 40, "slope": null}, "steady": {"used": 46, "slope": 72.0}, "reset": {"used": 5, "slope": null}})
    );
    assert_eq!(flow["unpublished"], 2);

    // Pages in any order, one of them twice, are the same walk; a walk that is not whole counts nothing.
    let mut shuffled = observed.clone();
    shuffled["pages"] = json!([
        observed["pages"][1],
        observed["pages"][0],
        observed["pages"][1]
    ]);
    assert_eq!(snapshot(&mut tool, &shuffled), flow);
    let faults = json!({"at": [["/pages", [observed["pages"][0]]], ["/pages/0/unreadable", 1], ["/pages/1/version", 2], ["/pages/1/after", "nowhere"], ["/end_version", 8], ["/place", "another"]]});
    for fault in faults["at"].as_array().unwrap() {
        let mut broken = observed.clone();
        *broken.pointer_mut(fault[0].as_str().unwrap()).unwrap() = fault[1].clone();
        let part = snapshot(&mut tool, &broken);
        assert_eq!(
            json!([part["coverage"]["tasks"], part["stages"], part["gate"]]),
            json!([false, {}, {}]),
            "{fault}"
        );
    }
}
