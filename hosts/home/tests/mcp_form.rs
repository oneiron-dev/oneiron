//! One form for facts a call of 2026-07-28 leaves out: the same call goes on with the answers, once, and nothing in
//! the form or its state lets anybody do what their Grant and the Gate would not.
use proofs_host::mcp::{Mcp, revision};
use proofs_host::program::{Home, Seat, task, with, world};
use serde_json::{Value, json};

fn desk() -> (Home, Seat) {
    let home = Home::with(&["tasks"]);
    let seat = home.seat("planner");
    home.give(seat.holder(), &["memory.read", "tasks.create"]);
    (home, seat)
}

fn capable(home: &Home, seat: &Seat) -> Mcp {
    let mut mcp = home.mcp(seat, &[]);
    mcp.meta = revision(json!({"elicitation": {"form": {}}}));
    mcp
}

/// A task's creation without these fields, as a named call.
fn call(name: &str, without: &[&str]) -> Value {
    let mut args = task("Kept line");
    args["brief"]["objective"] = json!("PRIVATE");
    without
        .iter()
        .for_each(|field| drop(args.as_object_mut().unwrap().remove(*field)));
    json!({"name": "tasks_create", "arguments": {"args": args, "call": name}})
}

/// The form a call is answered with: the call with the state it goes on from, and the fields asked for.
fn form(mcp: &mut Mcp, call: &Value) -> (Value, Value) {
    let asked = mcp.result("tools/call", call.clone());
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    assert!(!asked.to_string().contains("PRIVATE"));
    let forms = asked["inputRequests"].as_object().unwrap();
    assert_eq!(forms.len(), 1);
    let (key, form) = forms.iter().next().unwrap();
    let go_on = with(
        call,
        json!({"requestState": asked["requestState"], "inputResponses": {key: {"action": "accept", "content": {}}}}),
    );
    (
        go_on,
        form["params"]["requestedSchema"]["properties"].clone(),
    )
}

/// The same with the form answered.
fn answered(go_on: &Value, action: &str, content: Value) -> Value {
    let mut call = go_on.clone();
    for answer in call["inputResponses"].as_object_mut().unwrap().values_mut() {
        *answer = json!({"action": action, "content": content});
    }
    call
}

/// How a call ends: `done`, `held`, `refused` or an error's code; never a second form.
fn end(mcp: &mut Mcp, call: Value) -> String {
    let answer = mcp.ask("tools/call", call);
    if answer["error"].is_object() {
        return answer["error"]["code"].to_string();
    }
    assert_eq!(answer["result"]["resultType"], "complete", "{answer}");
    match &answer["result"]["structuredContent"]["answer"] {
        Value::String(word) => word.clone(),
        _ => "refused".to_string(),
    }
}

fn lines(home: &Home) -> Vec<Value> {
    let all = json!({"asked": null, "origin": null, "role": null, "live_only": false, "count": 50});
    let tasks = home.owner("tasks.list", all)["tasks"].take();
    tasks
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task[1]["line"].clone())
        .collect()
}

#[test]
fn one_form_and_same_call() {
    let (home, seat) = desk();
    let mut mcp = capable(&home, &seat);
    let (go_on, fields) = form(&mut mcp, &call("both", &["line", "watch"]));
    assert_eq!(
        fields,
        json!({"line": {"type": "string"}, "watch": {"type": "boolean"}})
    );
    assert!(lines(&home).is_empty(), "nothing is done before the answer");
    let filled = answered(&go_on, "accept", json!({"line": "Ship it", "watch": false}));
    for _ in 0..2 {
        assert_eq!(end(&mut mcp, filled.clone()), "done");
    }
    let other = answered(&go_on, "accept", json!({"line": "Another", "watch": false}));
    assert_eq!(end(&mut mcp, other), "refused", "one name is one call");
    assert_eq!(lines(&home), ["Ship it"]);

    let (go_on, fields) = form(&mut mcp, &call("one", &["watch"]));
    assert_eq!(fields, json!({"watch": {"type": "boolean"}}));
    for action in ["decline", "cancel"] {
        assert_eq!(
            end(&mut mcp, answered(&go_on, action, Value::Null)),
            "refused"
        );
    }
    assert_eq!(lines(&home).len(), 1);

    // A client that shows no form gets the refusal a legacy one gets.
    let missing = call("plain", &["line"]);
    let mut refusal = |meta: Value| {
        mcp.meta = meta;
        mcp.result("tools/call", missing.clone())["content"].take()
    };
    let legacy = refusal(Value::Null);
    assert!(legacy.to_string().contains("line"), "{legacy}");
    for capabilities in [json!({}), json!({"elicitation": {"url": {}}})] {
        assert_eq!(refusal(revision(capabilities)), legacy);
    }
}

#[test]
fn facts_do_not_authorise() {
    let (home, seat) = desk();
    let mut mcp = capable(&home, &seat);

    // No form for what the seat may not do, for a wrong field, or for a verb whose facts are not asked for.
    let mut elsewhere = call("a", &["line"]);
    elsewhere["arguments"]["place"] = world();
    let mut wrong = call("b", &["line"]);
    wrong["arguments"]["args"]["watch"] = json!("yes");
    let other = json!({"name": "tasks_get", "arguments": {"args": {}}});
    for call in [elsewhere, wrong, call("c", &["line", "brief"]), other] {
        assert_eq!(end(&mut mcp, call), "refused");
    }

    // The answers belong to the very call the form was made for, from its own seat, and to the fields it asked for.
    let (go_on, _) = form(&mut mcp, &call("d", &["line", "watch"]));
    let whole = json!({"line": "Never", "watch": false});
    let good = answered(&go_on, "accept", whole.clone());
    let changes = json!({"at": [
        ["/requestState", "forged"],
        ["/name", "tasks.create"],
        ["/arguments/call", "e"],
        ["/arguments/args/open_to_take", true],
        ["/arguments/args", good["arguments"]["args"].to_string()],
        ["/inputResponses", {"other": {"action": "accept", "content": whole}}],
    ]});
    for change in changes["at"].as_array().unwrap() {
        let mut call = good.clone();
        *call.pointer_mut(change[0].as_str().unwrap()).unwrap() = change[1].clone();
        assert_ne!(end(&mut mcp, call), "done", "{change}");
    }
    for content in [
        json!({"line": "Never"}),
        with(&whole, json!({"role": "Goal"})),
        json!({"line": 5, "watch": false}),
    ] {
        assert_ne!(end(&mut mcp, answered(&go_on, "accept", content)), "done");
    }
    let peer = home.seat("peer");
    home.give(peer.holder(), &["memory.read", "tasks.create"]);
    assert_ne!(end(&mut capable(&home, &peer), good.clone()), "done");
    assert!(lines(&home).is_empty());

    // What the Owner wants to be asked about waits for him after the form as it would without one.
    home.always_ask(&seat);
    assert_eq!(end(&mut mcp, good), "held");
    assert!(lines(&home).is_empty());
}
