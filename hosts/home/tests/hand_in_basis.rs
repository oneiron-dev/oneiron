//! `program.hand_in_cut`: the history of a task's accepted hand-ins and the one that stands, under a stamp that every
//! hand-in and landing of the place moves; and who may hand in at all.
use host_home::linked::linked;
use pack_program::{HOST, LAND_SCRIPT, PATH};
use proofs_host::program::{Home, with, word};
use proofs_host::seats::table::hand_in;
use proofs_host::seats::{Served, id};
use proofs_host::shows;
use proofs_host::{Answer, Build, Route, Service};
use serde_json::{Value, json};

/// The act power of the hand-in: as shipped a member has it, and hands in what another holds.
const POWER: &str = "program.power.hand_in";

fn cut(home: &Home, task: &Value) -> Value {
    home.owner("program.hand_in_cut", json!({"work": task}))
}

/// The history of the task is these proofs, and the one that stands is this.
#[track_caller]
fn stands(home: &Home, task: &Value, history: &[&Value], current: &Value) -> Value {
    let mut seen = cut(home, task);
    shows!(seen, {"history": history, "current": current});
    seen["cut"].take()
}

#[test]
fn hand_in_basis() {
    let mut home = Home::with(&["tasks", "program"]);
    home.never_ask();
    let [builder, second, onlooker, blind] =
        ["builder", "second", "onlooker", "blind"].map(|label| home.seat(label));
    home.member(&builder);
    home.member(&second);
    home.give(
        onlooker.holder(),
        &["program.hand_in", "tasks.get", "memory.read"],
    );
    home.give(
        blind.holder(),
        &["program.hand_in", "program.hand_in_cut", "tasks.get"],
    );
    let task = &home.open_task("review it");
    let empty = stands(&home, task, &[], &Value::Null);
    shows!(empty, {"revision": 0, "through": 0});
    let attempt = home.takes(&builder, task);
    // A seat that sees who holds the task, and has no act power, hands in nothing: the Owner is asked.
    let seen = home.by(&onlooker, "tasks.get", json!({"task": task}));
    shows!(seen, {"holder": builder.id, "attempt": attempt});
    home.held_for(&onlooker, "program.hand_in", hand_in(task, "wrong"), POWER);
    // Work that is no task leaves no proof and moves no cut.
    let plain = home.by(&builder, "program.hand_in", hand_in(&json!("plain"), "A"));
    assert!(plain["proof"].is_null());
    assert_eq!(stands(&home, task, &[], &Value::Null), empty);

    let [a, b, c] = ["A", "B", "A"].map(|head| home.submits(&builder, task, head));
    shows!(c, {"task": task, "holder": builder.id, "attempt": attempt, "head": "A"});
    let three = stands(&home, task, &[&a, &b, &c], &c);
    assert_eq!(three["revision"], 3);
    // A seat that sees no task reads an empty history and cannot take the slot, however it spells the work: its second
    // spelling meets the ask that the first one left waiting.
    let unseen = home.by(&blind, "program.hand_in_cut", json!({"work": task}));
    shows!(unseen, {"history": [], "current": null, "cut": empty});
    let spelled = json!(task.as_str().unwrap().to_uppercase());
    let forged = |work: &Value| with(&hand_in(work, "forged"), json!({"branch": "evil"}));
    home.held_for(&blind, "program.hand_in", forged(task), POWER);
    home.refuses(
        &blind,
        "program.hand_in",
        forged(&spelled),
        "checkin.opening_request_waits",
    );
    let facet = with(&home.place, json!({"facet": {"One": id("a facet")}}));
    let inside = home.call_as(&builder, &facet, "program.hand_in", hand_in(task, "inside"));
    assert_eq!(word(&inside), "program.claim_unread");
    home.restart();
    assert_eq!(stands(&home, task, &[&a, &b, &c], &c), three);

    // Given back and taken by another: the history goes on, each proof with its own holder and try.
    home.by(
        &builder,
        "tasks.give_back",
        json!({"task": task, "text": "over to you", "attempt": attempt}),
    );
    let again = home.takes(&second, task);
    assert_ne!(again, attempt);
    let d = home.submits(&second, task, "D");
    stands(&home, task, &[&a, &b, &c, &d], &d);
    // A member hands in what another holds, by the act power: the proof is of the holder and its try.
    let e = home.submits(&builder, task, "E");
    shows!(e, {"holder": second.id, "attempt": again, "head": "E"});
    let five = stands(&home, task, &[&a, &b, &c, &d, &e], &e);
    home.owner(
        "program.restore_landing",
        json!({"work": task, "branch": "change", "commit": "merged"}),
    );
    let landed = stands(&home, task, &[&a, &b, &c, &d, &e], &Value::Null);
    assert_eq!(
        landed["revision"].as_u64(),
        five["revision"].as_u64().map(|n| n + 1)
    );
    // No act power opens a task that nobody holds and nobody may take: the call is refused, and nobody is asked.
    let withheld = &home.task(&home.place, "not yet", None, json!({}));
    home.refuses(
        &onlooker,
        "program.hand_in",
        hand_in(withheld, "early"),
        "program.not_the_holder",
    );
}

/// The Owner's own hand-in stands for the member who holds the task. After that try is given back, a second hand-in
/// has no proof, and a landing of it that the scan stops does not bring the first back.
#[test]
fn scan_hit_on_second_no_proof_landing_does_not_resurrect_superseded_proof() {
    let service = Service::start(vec![Route::new("POST", PATH, |seen| {
        let asked: Value = serde_json::from_slice(&seen.body).unwrap();
        let lands = asked["command"] == json!(LAND_SCRIPT);
        let out = if lands {
            "LAND scan-hit the scan exited 1; nothing was pushed | a.rs:1"
        } else {
            "green"
        };
        let tree = (!lands).then(|| json!({"commit": "aaaa", "changed": false}));
        let answer = json!({"exit": 0, "millis": 1, "out": [out], "err": [], "tree": tree, "fence": null, "refused": null, "admitted": null});
        Answer::new(200, answer.to_string().into_bytes())
    })]);
    let network = Build::default().reaching(HOST, &service).network;
    let home = Served::changed(linked, "tasks program", move |opening| {
        opening.network = network.clone()
    });
    home.never_ask();
    let builder = home.seat("builder");
    home.member(&builder);
    let task = &home.open_task("scan it");
    let attempt = home.takes(&builder, task);
    let hands_in = || home.owner("program.hand_in", hand_in(task, "aaaa"))["proof"].take();
    let landing = |state: &str| {
        home.owner(
            "program.land",
            json!({"work": task, "target": "main", "remote": "origin", "private": ""}),
        );
        home.until("the landing's end", || {
            let seen = home.owner("program.landing", json!(task));
            (seen["state"] == state && seen["why"].is_string()).then_some(())
        });
    };
    let first = hands_in();
    shows!(first, {"holder": builder.id, "attempt": attempt});
    home.owner(
        "program.run",
        json!({"work": task, "worktree": "/r", "command": "check", "expect": "green", "env": []}),
    );
    // The run's answer is heard in a turn of its own.
    home.passes(3);
    landing("HandedIn");
    stands(&home, task, &[&first], &first);
    home.by(
        &builder,
        "tasks.give_back",
        json!({"task": task, "text": "no more", "attempt": attempt}),
    );
    assert!(hands_in().is_null());
    landing("HandedIn");
    stands(&home, task, &[&first], &Value::Null);
}
