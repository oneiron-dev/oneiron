//! What a seat's harness finds at `oneiron mcp`: with Code Mode the two short tools and a guide, without it `call` and
//! `help`, and with `--tools` the chosen verbs of its Grant beside Code Mode.
use proofs_host::program::{Home, note, with};
use serde_json::{Value, json};

#[test]
fn mcp_initial_projection() {
    let home = Home::with(&["notes", "codemode"]);
    home.never_ask();
    home.set("codemode.outside_code.review", json!({"Bool": false}));
    let seat = home.seat("seat");
    home.give(
        seat.holder(),
        &["memory.read", "notes.find", "notes.create"],
    );
    // Code Mode installed and not granted: the seat calls verbs by name through `call` and finds them with `help`.
    let mut mcp = home.mcp(&seat, &[]);
    assert_eq!(mcp.tools(), ["call", "help", "reply_more"]);
    let rejected = home.run_as(&seat, ["mcp", "--full"]);
    assert_eq!(rejected.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("--tools"));
    let verbs = home.mcp(&seat, &["--tools", "notes"]).tools();
    assert!(verbs.is_sorted() && verbs.contains(&"notes_find".to_string()));
    assert!(!verbs.contains(&"notes_archive".to_string()));

    let program = |code: &str, input: &str| json!({"code": code, "input": input});
    home.give(seat.holder(), &["codemode.resume"]);
    assert_eq!(mcp.tools(), ["call", "help", "reply_more"]);
    assert_eq!(
        mcp.word("execute", program("finish(input)", "")),
        "grant.missing_power"
    );
    home.give(seat.holder(), &["codemode.execute"]);
    assert_eq!(mcp.tools(), ["execute", "help", "reply_more", "resume"]);
    // `--tools` chooses the flat verbs beside Code Mode; it never hides Code Mode.
    let scoped = home.mcp(&seat, &["--tools", "notes"]).tools();
    for tool in ["execute", "help", "resume", "notes_find"] {
        assert!(
            scoped.contains(&tool.to_string()),
            "{tool} with --tools notes: {scoped:?}"
        );
    }

    // The instructions stay short and name each branch of the Grant's verbs, and under it the verbs themselves in the
    // detail the Owner sets: none of them while nothing is set.
    let setup = mcp.result("initialize", json!({}))["instructions"].take();
    assert!(setup.as_str().unwrap().len() <= 8_000, "{setup}");
    let mut line = |verb: &str| {
        let setup = mcp.result("initialize", json!({}))["instructions"].take();
        let lines = setup.as_str().unwrap().lines();
        lines
            .filter(|line| line.starts_with(verb))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(line("notes (").lines().count(), 1, "{setup}");
    assert_eq!(line("notes.find"), "");
    assert_eq!(line("notes.archive"), "");
    home.set(
        "codemode.setup_detail",
        json!({"Map": {"notes": {"Text": "full"}}}),
    );
    assert!(line("notes.find").contains("\"words\""));
    assert_eq!(line("notes.archive"), "");
    home.set(
        "codemode.setup_detail",
        json!({"Map": {"notes": {"Text": "names"}}}),
    );
    assert_eq!(line("notes.find"), "notes.find");
    assert_eq!(line("notes.archive"), "");

    // A verb that is not listed is called by its name, and the Gate judges a program's calls like any other's.
    let quince = note("observation", "Quince", "Quince in flower", &[]);
    let quince = json!({"args": with(&quince, json!({"source": "Observed"}))});
    let made = mcp.output("notes_create", quince);
    let code =
        "try { await globalThis.__callVerb('notes.archive', {note: input}); finish('done'); }
        catch (e) { finish(e instanceof Denied ? e.word : String(e)); }";
    let run = json!({"code": code, "input": made["note"], "imports": ["notes.archive"]});
    let run = mcp.call("execute", run);
    assert_eq!(run["content"][0]["text"], "grant.missing_power", "{run}");
    let ended = json!({"run_ref": run["structuredContent"]["output"]["run"]});
    assert_eq!(mcp.word("resume", ended), "codemode.run_ended");

    // With nothing set, the reply that made the note and the one that finds it both name it by its short number.
    let find = json!({"words": "quince", "kind": null, "count": null});
    let note = home.by(&seat, "notes.find", find.clone())[0]["note"]["note"].take();
    let number = home.number(&seat, &note, "notes.find", find.clone());
    let found = mcp.output("notes_find", json!({ "args": find }))[0]["note"]["note"].take();
    assert_eq!([&found, &made["note"]], [&number; 2]);

    // The start's map lies in the key folder and is read whole, in parts within the budget.
    let map = "café, 雪 \" \n".repeat(200);
    std::fs::write(seat.folder.join("start-map"), &map).unwrap();
    let mut mcp = home.mcp(&seat, &["--reply-budget", "800"]);
    assert!(mcp.tools().contains(&"start_map".to_string()));
    let first = mcp.call("start_map", json!({}));
    assert!(first.to_string().len() < 800 && mcp.whole(first) == map);
    assert_eq!(
        home.setting("codemode.setup_detail")["notes"],
        Value::from("names")
    );
}
