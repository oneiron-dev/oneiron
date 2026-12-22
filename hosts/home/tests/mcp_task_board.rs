//! The board and the start at the door, as a harness without a hook gets them from `oneiron mcp --start-at-door`.
use proofs_host::program::{Home, task, with};
use serde_json::{Value, json};

/// The board comes whole with `initialize` and as changes in the next reply, the start once more in that first reply.
#[test]
fn mcp_task_board() {
    let home = Home::with(&["tasks", "board"]);
    home.never_ask();
    let seat = home.seat("reader");
    home.member(&seat);
    let args = with(&task("Inspect the sails"), json!({"open_to_take": true}));
    let task = home.by(&seat, "tasks.create", args)["task"].clone();

    home.owner("tasks.take", json!({ "task": task }));

    let mut mcp = home.mcp(&seat, &["--start-at-door"]);
    let init = mcp.result("initialize", json!({}));
    let shown = init["board"]["keyframe"].as_str().unwrap();
    assert!(
        shown.contains("Inspect the sails")
            && init["instructions"]
                .as_str()
                .unwrap()
                .contains("Inspect the sails")
    );

    let done =
        json!({"task": task, "attempt": null, "result": "checked", "behind": null, "judged": null});
    home.owner("tasks.finish", done);
    let small = json!({"args": "vault.crypto_policy"});
    let first = mcp.call("setting_read", small.clone())["structuredContent"].take();
    assert_eq!(first["board"]["run"], init["board"]["run"]);
    assert_eq!(first["board"]["keyframe"], "");
    let change = json!({"key": format!("tasks:{}", task.as_str().unwrap()), "line": "Done"});
    assert_eq!(first["board"]["changes"], json!([change]));
    assert!(first["start_at_the_door"].is_string());
    let second = mcp.call("setting_read", small)["structuredContent"].take();
    assert_eq!(
        (&second["board"], &second["start_at_the_door"]),
        (&Value::Null, &Value::Null)
    );
}
