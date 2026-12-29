//! A `program.run` as a task of `io.modelcontextprotocol/tasks`: the id names one run, for its own seat alone, and
//! outlives the server; it never pretends, and carries nothing of the command, its place or its output.
use proofs_host::mcp::{Mcp, revision};
use proofs_host::program::{Home, wait_for, with};
use serde_json::{Value, json};
use std::fs;

const TASKS: &str = "io.modelcontextprotocol/tasks";

struct Runs {
    home: Home,
    folder: String,
}

impl Runs {
    fn new() -> Runs {
        let home = Home::with(&["program", "talk"]);
        home.never_ask();
        let folder = home.file("SECRET_FOLDER");
        fs::create_dir(&folder).unwrap();
        Runs {
            folder: folder.display().to_string(),
            home,
        }
    }

    /// A call of `program_run`: a command that says SECRET and ends well when it says OK.
    fn call(&self, work: &str, command: &str) -> Value {
        let env = json!([["SECRET_NAME", "SECRET_VALUE"]]);
        json!({"args": {"work": work, "worktree": self.folder, "command": format!("echo SECRET; {command}"), "expect": "OK", "env": env}, "call": work})
    }
}

/// The task once it works no more.
fn ended(mcp: &mut Mcp, id: &Value) -> Value {
    wait_for("the run's end", || {
        let task = mcp.result("tasks/get", json!({ "taskId": id }));
        if task["status"] == "working" {
            assert!(task.get("result").is_none() && task.get("error").is_none());
            return None;
        }
        assert!(!task.to_string().contains("SECRET"), "{task}");
        Some(task)
    })
}

#[test]
fn program_ticket_survives_restart() {
    let runs = Runs::new();
    let home = &runs.home;
    let seat = home.seat("seat");
    home.member(&seat);
    let start = || {
        let mut mcp = home.mcp(&seat, &[]);
        mcp.meta = revision(json!({"extensions": {TASKS: {}}}));
        mcp
    };
    let mut mcp = start();
    let waits = runs.call("waits", "while [ ! -e go ]; do sleep 0.02; done; echo OK");
    let made = mcp.call("program_run", waits.clone());
    let id = &made["taskId"];
    assert_eq!(
        (&made["status"], &made["pollIntervalMs"]),
        (&json!("working"), &json!(5000)),
        "{made}"
    );
    assert!(!made.to_string().contains("SECRET"));

    // The same named call is the same run; the pace is the Owner's.
    let mut defaults = home.owner("setting.read", json!("talk.lead.defaults"))["value"].take();
    defaults["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int": 2500});
    home.set("talk.lead.defaults", defaults);
    let again = mcp.call("program_run", waits);
    assert_eq!(
        (
            &again["taskId"],
            &again["pollIntervalMs"],
            &again["createdAt"]
        ),
        (id, &json!(2500), &made["createdAt"])
    );
    let answer = json!({"taskId": id, "inputResponses": {"k": {"action": "accept"}}});
    assert_eq!(mcp.error("tasks/update", answer), -32602);
    assert_eq!(mcp.error("tasks/list", json!({})), -32601);

    drop(mcp);
    let mut mcp = start();
    assert_eq!(
        mcp.result("tasks/get", json!({ "taskId": id }))["lastUpdatedAt"],
        made["createdAt"]
    );
    fs::write(home.file("SECRET_FOLDER/go"), "").unwrap();
    let done = ended(&mut mcp, id);
    let seen = &done["result"]["structuredContent"];
    assert_eq!(
        (&done["status"], &done["result"]["isError"]),
        (&json!("completed"), &json!(false)),
        "{done}"
    );
    assert_eq!(
        (&seen["work"], &seen["exit"], &seen["passed"]),
        (&json!("waits"), &json!(0), &json!(true))
    );
    assert_eq!(done["createdAt"], made["createdAt"]);
    drop(mcp);
    assert_eq!(start().result("tasks/get", json!({ "taskId": id })), done);
}

#[test]
fn program_run_cancel_stops_running_process_and_refuses_completed_run() {
    let runs = Runs::new();
    let home = &runs.home;
    let seat = home.seat("seat");
    home.member(&seat);
    let mut mcp = home.mcp(&seat, &[]);
    mcp.meta = revision(json!({"extensions": {TASKS: {}}}));

    let waits = runs.call("waits", "while [ ! -e go ]; do sleep 0.02; done; echo OK");
    let made = mcp.call("program_run", waits);
    assert_eq!(made["status"], "working", "{made}");
    let id = &made["taskId"];
    assert_eq!(
        mcp.result("tasks/cancel", json!({ "taskId": id })),
        json!({"resultType": "complete"})
    );
    let stopped = ended(&mut mcp, id);
    assert_eq!(stopped["status"], "failed", "{stopped}");
    assert_eq!(stopped["statusMessage"], "program run stopped");
    assert_eq!(mcp.error("tasks/cancel", json!({ "taskId": id })), -32602);

    let quick = mcp.call("program_run", runs.call("quick", "echo OK"));
    let id = &quick["taskId"];
    assert_eq!(ended(&mut mcp, id)["status"], "completed");
    assert_eq!(mcp.error("tasks/cancel", json!({ "taskId": id })), -32602);

    // Reading one's own receipt does not grant a stop. The child can still finish on its own.
    let limited = home.seat("limited");
    home.give(
        limited.holder(),
        &["memory.read", "program.run", "program.receipts"],
    );
    let mut other = home.mcp(&limited, &[]);
    other.meta = mcp.meta.clone();
    let command = "while [ ! -e finish ]; do sleep 0.02; done; echo OK";
    let made = other.call("program_run", runs.call("limited", command));
    let id = &made["taskId"];
    assert_eq!(other.error("tasks/cancel", json!({ "taskId": id })), -32602);
    let live = other.result("tasks/get", json!({ "taskId": id }));
    assert_eq!(live["status"], "working", "{live}");
    fs::write(home.file("SECRET_FOLDER/finish"), "").unwrap();
    let done = ended(&mut other, id);
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["structuredContent"]["exit"], 0);
}

/// An id shows its own run, never the newest of that work, to the seat that made it at its place while it may read.
#[test]
fn receipt_not_latest_and_not_authority() {
    let runs = Runs::new();
    let home = &runs.home;
    let [alice, bob, carol] = ["alice", "bob", "carol"].map(|name| home.seat(name));
    let grant = home.give(
        alice.holder(),
        &["memory.read", "program.run", "program.receipts"],
    );
    home.member(&bob);
    home.give(carol.holder(), &["memory.read", "program.run"]);
    let declared = revision(json!({"extensions": {TASKS: {}}}));
    let start = |seat, place: &Value| {
        let mut mcp = home.mcp_at(seat, place, &[]);
        mcp.meta = declared.clone();
        mcp
    };
    let mut mcp = start(&alice, &home.place);
    let failed = mcp.call("program_run", runs.call("work", "exit 7"))["taskId"].clone();
    let first = ended(&mut mcp, &failed);
    let second = with(&runs.call("work", "echo OK"), json!({"call": "second"}));
    let second = mcp.call("program_run", second)["taskId"].clone();
    assert_eq!(ended(&mut mcp, &second)["result"]["isError"], false);
    assert_eq!(first["result"]["structuredContent"]["exit"], 7);
    assert_eq!(
        (ended(&mut mcp, &failed), &first["result"]["isError"]),
        (first.clone(), &json!(true))
    );

    // Another seat, another place, a changed id and a made-up one get one and the same answer.
    let no_task = |mcp: &mut Mcp, id: &Value| {
        for method in ["tasks/get", "tasks/cancel", "tasks/update"] {
            let answer = mcp.ask(method, json!({"taskId": id, "inputResponses": {}}));
            assert_eq!(
                answer["error"],
                json!({"code": -32602, "message": "Task not found"}),
                "{method}"
            );
        }
    };
    let changed = json!(format!("{}0", failed.as_str().unwrap()));
    no_task(&mut mcp, &json!("made-up"));
    no_task(&mut mcp, &changed);
    no_task(&mut start(&bob, &home.place), &failed);
    no_task(&mut start(&alice, &proofs_host::program::world()), &failed);

    // A client that did not declare the add-on is told so whatever it asks for, and gets plain answers of its runs, as
    // does a call with no name and a seat that may not read the receipts.
    mcp.meta = revision(json!({}));
    for id in [&failed, &json!("made-up")] {
        assert_eq!(mcp.error("tasks/get", json!({ "taskId": id })), -32021);
    }
    let plain = |mcp: &mut Mcp, work: &str, name: Value| {
        let made = mcp.output(
            "program_run",
            with(&runs.call(work, "echo OK"), json!({ "call": name })),
        );
        assert_eq!(made["work"], work);
    };
    plain(&mut mcp, "undeclared", json!("one"));
    mcp.meta = declared.clone();
    plain(&mut start(&carol, &home.place), "unread", json!("three"));

    home.take_back(&grant);
    no_task(&mut mcp, &failed);
}
