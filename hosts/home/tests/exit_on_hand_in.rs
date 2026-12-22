//! `tasks.pause_handed_in`: an adapter that may do nothing else pauses a task on its holder's own newest hand-in,
//! and on nothing older, other or guessed; the pause closes the task to everyone until an operator resumes that very
//! pause.
use proofs_host::program::{Home, Seat, with, word, world};
use proofs_host::seats::table::hand_in;
use proofs_host::seats::{id, shows};
use proofs_host::shows;
use serde_json::{Value, json};

const PAUSE: &str = "tasks.pause_handed_in";

fn args(home: &Home, task: &Value, head: &str, seq: u64) -> Value {
    let expected = home.cuts(Some(task));
    json!({"task": task, "attempt": expected["attempt"], "reason": "an honest exit", "head": head, "session": "exit", "session_id": "one", "via": "honest-exit", "hand_in_seq": seq, "expected": expected})
}

fn tries(home: &Home, task: &Value) -> Value {
    home.owner("tasks.tries", json!({"task": task}))
}

#[test]
fn exit_on_hand_in() {
    let mut home = Home::with(&["tasks", "program"]);
    home.never_ask();
    let seats = ["builder", "second", "adapter", "operator"].map(|label| home.seat(label));
    let [builder, second, adapter, operator] = &seats;
    home.member(builder);
    home.member(second);
    let own =
        "memory.read tasks.list tasks.get tasks.tries program.hand_in_cut tasks.pause_handed_in";
    home.grant_of(adapter, own, json!({}));
    let own = "memory.read tasks.get tasks.tries tasks.dispatch";
    home.grant_of(operator, own, json!({}));
    let refused = |home: &Home, who: &Seat, verb: &str, args: Value| {
        let before = home.cuts(None);
        let word = home.refused(who, verb, args);
        assert_eq!(home.cuts(None), before, "{verb}: {word}");
        word
    };
    let (head, later) = ("ab".repeat(20), "cd".repeat(20));
    let task = &home.open_task("ship it");
    let attempt = home.takes(builder, task);
    refused(&home, adapter, PAUSE, args(&home, task, &head, 1));
    // The same head handed in twice: only the second stands.
    let [first, stands] = [(); 2].map(|()| home.submits(builder, task, &head)["id"].take());
    let valid = args(&home, task, &head, 2);
    assert_eq!(valid["expected"]["hand_in"], stands);

    let kit = json!({"task": task, "attempt": attempt, "reason": "a pause", "head": head, "session": "kit", "session_id": "one", "via": "honest-exit", "hand_in_seq": null});
    let give_back = json!({"task": task, "text": "no", "attempt": attempt});
    home.refused_each(
        adapter,
        json!([
            ["tasks.steer", {"Close": {"task": task, "reason": "no"}}, "grant.missing_power"],
            ["tasks.dispatch", {"gives": [{"task": task, "to": second.id}]}, "grant.missing_power"],
            ["tasks.give_back", give_back, "grant.missing_power"],
            ["tasks.pause", kit, "grant.missing_power"]
        ]),
    );
    assert_eq!(home.cuts(Some(task)), valid["expected"]);
    let elsewhere = home.call_as(adapter, &world(), PAUSE, valid.clone());
    assert_eq!(word(&elsewhere), "grant.missing_power");
    // The holder may not pause its own hand-in, with the power or by the kit's own verb.
    home.give(builder.holder(), &[PAUSE]);
    refused(&home, builder, PAUSE, valid.clone());
    refused(&home, builder, "tasks.pause", kit);
    let next = |cut: &str| json!(valid["expected"][cut]["revision"].as_u64().unwrap() + 1);
    for (at, wrong) in [
        ("/hand_in_seq", json!(0)),
        ("/hand_in_seq", json!(1)),
        ("/expected/hand_in", first),
        ("/expected/attempt", json!(id("a try"))),
        ("/expected/holder", second.id.clone()),
        ("/expected/holder", Value::Null),
        ("/expected/tasks/revision", next("tasks")),
        ("/expected/program/revision", next("program")),
        ("/attempt", json!(id("a try"))),
        ("/head", json!(later)),
        ("/head", json!("AB".repeat(20))),
        ("/via", json!("kit/pause")),
        ("/reason", json!("   ")),
        ("/session", json!("two\nlines")),
        ("/session_id", json!("")),
    ] {
        let mut args = valid.clone();
        *args.pointer_mut(at).unwrap() = wrong;
        refused(&home, adapter, PAUSE, args);
    }

    let paused = home.by(adapter, PAUSE, valid.clone());
    shows!(paused, {"task": task, "state": "Open", "attempt": attempt});
    home.restart();
    let seen = tries(&home, task);
    let pause = &seen["handed_in_pauses"][0]["id"];
    let own =
        json!({"id": pause, "by": adapter.id, "attempt": attempt, "reason": "an honest exit"});
    let of_it = json!({"holder": builder.id, "hand_in": stands, "hand_in_seq": 2});
    let of_it = with(&own, of_it);
    let ended = json!({"how": "GivenBack", "text": "an honest exit"});
    shows!(seen, {"tries": [{"by": builder.id, "ended": ended}], "pauses": [own], "handed_in_pauses": [of_it]});
    let closed = json!({"state": "Open", "open_to_take": false, "holder": null, "attempt": null});
    shows(&home.owner("tasks.get", json!({"task": task})), closed);
    let resume = |pause: &Value| json!({"Resume": {"task": task, "pause": pause}});
    for (who, verb, args) in [
        (second, "tasks.take", json!({"task": task})),
        (builder, "tasks.accept", json!({"task": task})),
        (builder, "tasks.give_back", give_back),
        (builder, "program.hand_in", hand_in(task, &head)),
        (adapter, PAUSE, valid.clone()),
        (adapter, "tasks.steer", resume(pause)),
        (operator, "tasks.steer", resume(&json!(id("a pause")))),
    ] {
        refused(&home, who, verb, args);
    }

    home.by(operator, "tasks.steer", resume(pause));
    refused(&home, operator, "tasks.steer", resume(pause));
    let again = home.takes(second, task);
    assert_ne!(again, attempt);
    // The new try has no hand-in of its own yet; its own is the third.
    refused(&home, adapter, PAUSE, args(&home, task, &head, 2));
    home.submits(second, task, &later);
    home.by(adapter, PAUSE, args(&home, task, &later, 3));
    let newer = &tries(&home, task)["handed_in_pauses"][1]["id"];
    refused(&home, operator, "tasks.steer", resume(pause));
    home.by(operator, "tasks.steer", resume(newer));
    let seen = home.owner("tasks.get", json!({"task": task}));
    assert_eq!(seen["open_to_take"], true);

    let closed = &home.open_task("closed early");
    home.takes(builder, closed);
    home.submits(builder, closed, &head);
    let close = json!({"Close": {"task": closed, "reason": "done already"}});
    home.owner("tasks.steer", close);
    refused(&home, adapter, PAUSE, args(&home, closed, &head, 1));
}
