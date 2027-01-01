//! MCP 2026-07-28 beside the legacy revisions on one pipe of `oneiron mcp`: each message is answered in its own
//! revision, nothing is kept between messages, and the reply budget counts the line as that revision sends it.
use proofs_host::mcp::{page, revision};
use proofs_host::program::{Home, task, with};
use serde_json::{Value, json};

pub(super) fn all_served_versions() -> Value {
    json!([
        "2026-07-28",
        "2025-11-25",
        "2025-06-18",
        "2025-03-26",
        "2024-11-05"
    ])
}

#[test]
fn stateless_and_legacy() {
    let home = Home::with(&["tasks"]);
    home.never_ask();
    let seat = home.seat("seat");
    home.member(&seat);
    let mut mcp = home.mcp(&seat, &[]);

    // The legacy messages of a session, answered byte for byte alike with and without the other revision between.
    let legacy: Vec<String> = [
        json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"id": 2, "method": "tools/list"}),
        json!({"id": 3, "method": "resources/list"}),
        json!({"id": 4, "method": "tools/call", "params": {"name": "tasks_get", "arguments": 5}}),
        json!({"id": 5, "method": "initialize", "params": {"protocolVersion": "2026-07-28"}}),
    ]
    .map(|message| with(&message, json!({"jsonrpc": "2.0"})).to_string())
    .into();
    let alone: Vec<String> = legacy.iter().map(|line| mcp.line(line)).collect();
    assert!(alone[0].contains("\"2025-06-18\"") && alone[4].contains("\"2025-11-25\""));
    mcp.meta = revision(json!({}));
    let found = mcp.result("server/discover", json!({}));
    assert_eq!(found["supportedVersions"], all_served_versions());
    for (line, answer) in legacy.iter().zip(&alone) {
        assert_eq!(&mcp.line(line), answer);
        mcp.meta = revision(json!({"extensions": {"io.modelcontextprotocol/tasks": {}}}));
        assert_eq!(mcp.result("server/discover", json!({})), found);
    }
    mcp.tell(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);

    // This revision lists the same tools, and refuses what is not its own instead of answering as legacy.
    mcp.meta = revision(json!({}));
    let listed: Value = serde_json::from_str(&alone[1]).unwrap();
    assert_eq!(
        mcp.result("tools/list", json!({}))["tools"],
        listed["result"]["tools"]
    );
    assert_eq!(mcp.error("ping", json!({})), -32601);
    let whole = mcp.meta.clone();
    mcp.meta["io.modelcontextprotocol/protocolVersion"] = json!("2025-11-25");
    assert_eq!(mcp.error("tools/list", json!({})), -32022);
    mcp.meta
        .as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/protocolVersion");
    assert_eq!(mcp.error("tools/list", json!({})), -32602);

    // One call path: a named write is one write by either name and in either revision.
    let arguments = json!({"args": task("Mend the pipe"), "call": "once"});
    mcp.meta = whole;
    let made = mcp.output("tasks_create", arguments.clone());
    assert_eq!(mcp.output("tasks.create", arguments.clone()), made);
    mcp.meta = Value::Null;
    assert_eq!(mcp.output("tasks_create", arguments), made);
}

#[test]
fn budget_includes_current_envelope() {
    let home = Home::with(&["notes"]);
    let seat = home.seat("seat");
    home.member(&seat);
    let note = home.note(
        "observation",
        "Pipe",
        &"a \"line\" of é 雪 \\ \n".repeat(60),
        &[],
    );
    let find = json!({"args": {"document": {"entity": note["note"]}}});
    let started = |budget: usize| {
        let mut mcp = home.mcp(&seat, &["--reply-budget", &budget.to_string()]);
        let first = mcp.call("memory_read_document_at", find.clone());
        mcp.whole(first);
        mcp
    };
    let both = |budget: usize| {
        let mut mcp = started(budget);
        let mut line = |meta: Value| {
            mcp.meta = meta;
            let request = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "memory_read_document_at", "arguments": find, "_meta": mcp.meta}});
            mcp.line(&request.to_string())
        };
        [line(json!({})), line(revision(json!({})))]
    };
    let [legacy, current] = both(0);
    let read =
        |line: &str| -> Value { serde_json::from_str::<Value>(line).unwrap()["result"].take() };
    assert_eq!(
        current.len(),
        legacy.len() + r#""resultType":"complete","#.len()
    );
    let text = page(&read(&legacy)).1;

    // The budget that holds the legacy line drops this revision's structured copy; one byte less cuts it in parts.
    let [_, bare] = both(legacy.len());
    assert!(read(&bare).get("structuredContent").is_none());
    let output = |text: &str| serde_json::from_str::<Value>(text).unwrap()["output"].take();
    assert_eq!(output(&page(&read(&bare)).1), output(&text));
    let budget = bare.len() - 1;
    let mut mcp = started(budget);
    mcp.meta = revision(json!({}));
    let first = mcp.call("memory_read_document_at", find.clone());
    let (cursor, _) = page(&first);
    assert_eq!(output(&mcp.whole(first)), output(&text));

    // A part is given in the revision it was cut in.
    mcp.meta = Value::Null;
    let crossed = mcp.call("reply_more", json!({"cursor": cursor.unwrap()}));
    assert_eq!(crossed["isError"], true);
}
