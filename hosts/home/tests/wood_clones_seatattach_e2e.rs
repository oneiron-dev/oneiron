//! An attached resident forks itself through the stock program's JSON doors. The harness
//! is the attaching Owner; the lead spawns and reads its inbox with its own key.

use proofs_host::program::{Home, Seat, definition, output, wait_for, with, word};
use proofs_host::seats::key_of;
use serde_json::{Value, json};

fn attach(home: &Home) -> Seat {
    let powers = [
        "agentdef.get",
        "agentdef.seat_of",
        "dispatch.inbox",
        "dispatch.spawn",
        "memory.read",
    ];
    let fields = with(
        &definition(&powers, json!([])),
        json!({"seat": "seatattach"}),
    );
    let (lead, _) = home.resident("lead", fields);
    home.give(lead.holder(), &powers);
    let args = json!({"agent": lead.id, "harness": "house"});
    let attached = home.owner("seatattach.attach", args);
    assert_eq!(attached["agent"], lead.id);
    lead
}

fn fork(home: &Home, lead: &Seat, task: &str) -> Value {
    let note = home.note("observation", "Brief", task, &[]);
    let prompt = json!({"table": "memory.entity", "key": key_of(&note["note"])});
    let args = json!({"kind": "solo", "need": "review", "prompt": prompt});
    home.by(lead, "dispatch.spawn", args)["child"].take()
}

fn take(home: &Home, lead: &Seat, run: &Value, cursor: u64) -> Value {
    let args = json!({"agent": lead.id, "cursor": cursor});
    wait_for("the harness carries this fork", || {
        let page = home.owner("seatattach.wakes.take", args.clone());
        (&page["run"] == run).then_some(page)
    })
}

fn result(lead: &Seat, run: &Value) -> Value {
    json!({"agent": lead.id, "run": run, "end": "Ended", "streams": []})
}

#[test]
fn seatattach_verbs_accept_json_at_door_and_drive_dispatch_spawn_wood_clone_end_to_end() {
    let (mut home, _) = Home::of_a_making(&["--stock"]);
    home.never_ask();
    let lead = attach(&home);
    let inbox = || {
        let args = json!({"agent": lead.id});
        let shown = home.by(&lead, "dispatch.inbox", args);
        shown["wakes"].as_array().unwrap().clone()
    };
    let first = fork(&home, &lead, "Check the plan.");
    let page = take(&home, &lead, &first, 0);
    // Make the second try reach the busy attachment before returning the first result.
    let second = fork(&home, &lead, "Check the materials.");
    assert_ne!(first, second);
    let starts = wait_for("both children dispatched", || {
        let wakes = inbox();
        let starts = wakes
            .iter()
            .filter(|w| w["cause"]["kind"] == "dispatch.spawn");
        (starts.count() == 2).then_some(wakes)
    });
    assert!(
        !starts
            .iter()
            .any(|w| w["cause"]["kind"] == "dispatch.child")
    );
    let next = page["cursor"].as_u64().unwrap();
    for child in [&first, &second] {
        let page = if child == &first {
            page.clone()
        } else {
            take(&home, &lead, child, next)
        };
        let wakes = page["wakes"].as_array().unwrap();
        assert_eq!(wakes.len(), 1);
        let row = json!({"table": "dispatch.child", "key": key_of(child)});
        assert!(
            starts
                .iter()
                .any(|w| w["wake"] == wakes[0] && w["cause"]["row"] == row)
        );
        let args = json!({"agent": lead.id, "run": child});
        let alive = home.owner("seatattach.alive", args.clone());
        assert_eq!(alive["result"], false);
        let ack = home.owner("seatattach.wakes.ack", with(&args, json!({"wakes": wakes})));
        assert_eq!(ack["marked"], 1);
        let posted = home.owner("seatattach.result", result(&lead, child));
        assert_eq!(posted["first"], true);
        let cause = json!({"kind": "dispatch.child", "row": row});
        let after = wait_for("the lead receives this child's completion", || {
            let page = inbox();
            page.iter().any(|w| w["cause"] == cause).then_some(page)
        });
        assert!(!after.iter().any(|w| w["wake"] == wakes[0]));
    }
    home.stop();
    let rows = home.machine.stored_rows();
    let outcomes: Vec<_> = rows
        .iter()
        .filter(|(key, _)| key.table.as_str() == "run.work")
        .filter(|(_, row)| row.field_in_form::<Value>("kind").unwrap()["name"] == "dispatch.step")
        .map(|(_, row)| row.field_in_form::<Value>("outcome").unwrap())
        .collect();
    assert_eq!(outcomes, ["Done", "Done"]);
}

#[test]
fn seatattach_refuses_foreign_actor_result_or_detach() {
    let (home, _) = Home::of_a_making(&["--stock"]);
    home.never_ask();
    let lead = attach(&home);
    let other = home.person("other");
    home.give(other.holder(), &["seatattach.result", "seatattach.detach"]);
    let owner = home.owner_key("owner");
    let child = fork(&home, &lead, "Check the plan.");
    let page = take(&home, &lead, &child, 0);
    let forged = home.call_as(
        &other,
        &home.place,
        "seatattach.result",
        result(&lead, &child),
    );
    assert_eq!(word(&forged), "seatattach.not_attached");

    // The ordinary detach power is not the Owner's permission to detach somebody else.
    let agent = json!({"agent": lead.id});
    let detach = home.call_as(&other, &home.place, "seatattach.detach", agent.clone());
    assert_eq!(detach["result"]["answer"], "held", "{detach}");
    let asks = home.asks_of_at(&owner, &home.place);
    let ask = asks
        .iter()
        .find(|a| a["verb"] == "seatattach.detach" && a["asker"] == other.id)
        .expect("the Owner must open detach for another person");
    output(home.answer_power_ask_as(&owner, ask, "Deny"));
    let again = home.owner("seatattach.wakes.take", with(&agent, json!({"cursor": 0})));
    assert_eq!(again["wakes"], page["wakes"]);
    let detached = home.owner("seatattach.detach", agent);
    assert_eq!(detached["ended"], child);
}

#[test]
fn wood_clone_reattach_and_result_without_ack_with_stream_succeed() {
    let (mut home, _) = Home::of_a_making(&["--stock"]);
    home.never_ask();
    let lead = attach(&home);
    let child = fork(&home, &lead, "Check the joinery.");
    let row = json!({"table": "dispatch.child", "key": key_of(&child)});
    let wait_for_wake = |kind: &str| {
        let cause = json!({"kind": kind, "row": row});
        wait_for(kind, || {
            let inbox = home.by(&lead, "dispatch.inbox", json!({"agent": lead.id}));
            inbox["wakes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|w| w["cause"] == cause)
                .map(|w| w["wake"].clone())
        })
    };
    let spawn = wait_for_wake("dispatch.spawn");
    let again = json!({"agent": lead.id, "harness": "house"});
    let attached = home.owner("seatattach.attach", again.clone());
    assert_eq!(attached["agent"], lead.id);
    let page = take(&home, &lead, &child, 0);
    assert_eq!(page["wakes"], json!([spawn]));
    let args = json!({"agent": lead.id, "run": child});
    assert_eq!(home.owner("seatattach.alive", args)["result"], false);
    let streams = json!([{
        "label": "tool.report", "bytes": b"good fit".to_vec(), "used_a_secret": false
    }]);
    let post = with(&result(&lead, &child), json!({"streams": streams}));
    assert_eq!(home.owner("seatattach.result", post)["first"], true);
    wait_for_wake("dispatch.child");
    assert_eq!(home.owner("seatattach.attach", again)["agent"], lead.id);

    // Find the settled try rather than assuming a particular number of polls.
    home.stop();
    let rows = home.machine.stored_rows();
    let attempt = rows
        .iter()
        .find(|(key, _)| key.table == pack_agent_dispatch::kinds::EXHAUST)
        .expect("dispatch recorded the unacknowledged wake and stream")
        .1
        .field_in_form::<pack_agent_dispatch::forms::ExhaustArgs>("attempt")
        .unwrap();
    assert_eq!(json!(attempt.run), child);
    home.open();
    let exhaust = home.owner("dispatch.exhaust", json!(attempt));
    assert_eq!(exhaust["streams"], streams);
    assert_eq!(exhaust["undone"], page["wakes"]);
}
