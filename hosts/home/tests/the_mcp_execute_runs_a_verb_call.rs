//! A non-Owner lead key calling `execute` through its company door (`ONEIRON_DOOR=<vault>.seats`)
//! in a turn opened by `hook start` runs the guide's example and every verb named in the row
//! without a spurious `host.code_guest_trapped`, while real guest errors still trap.
use host_node::hook::{ROOM_VAR, SESSION_VAR};
use proofs_host::mcp::Mcp;
use proofs_host::program::{Home, Seat, fed, said, task, text, with};
use serde_json::{Value, json};

const GUIDE_EXAMPLE_COUNT: &str = r#"const found = await notes.find({ words: "plan", count: 5 });
const picked = found.map(({ note }) => ({ id: note.note, title: note.title }));
finish(JSON.stringify(picked.length));"#;

const GUIDE_EXAMPLE_PICKED: &str = r#"const found = await notes.find({ words: "plan", count: 5 });
const picked = found.map(({ note }) => ({ id: note.note, title: note.title }));
finish(JSON.stringify(picked));"#;

/// A throwaway home with a lead member holding the real member role across packs whose verbs
/// overlap as prefixes (`talk.session.ingest` / `talk.session.ingest.keep`, `tasks.ask` /
/// `tasks.ask.withdraw`, `tasks.cancel` / `tasks.cancel.force`), plus a plan note and a room.
fn lead_desk() -> (Home, Seat, Value, Value) {
    let home = Home::with(&["notes", "talk", "tasks", "board", "codemode"]);
    home.never_ask();
    home.plans();
    let lead = home.seat("lead-wonder");
    home.member(&lead);
    let room = home.room(&[&lead]);
    let plan =
        home.note_by(&lead, "plan", "Orchard plan", "Prune before frost.", &[])["note"].take();
    (home, lead, room, plan)
}

/// Opens a turn for `lead` with `oneiron hook start` through the company door.
fn open_hook_start(home: &Home, lead: &Seat, room: &Value, session: &str) -> String {
    let mut cmd = home.hook(lead, room, &["start"]);
    cmd.env("ONEIRON_HARNESS", "antigravity");
    let event = json!({ "session_id": session, "prompt": "check the plan" });
    said(fed(&mut cmd, event.to_string().as_bytes()))
}

/// Starts the plain `oneiron --as <lead> mcp` door in the session (no `--full`, no `ONEIRON_AS`)
/// and performs `initialize` + `notifications/initialized`, returning the initialize result.
fn open_plain_mcp(home: &Home, lead: &Seat, room: &Value, session: Option<&str>) -> (Mcp, Value) {
    let room_id = text(room);
    let mut env = vec![(ROOM_VAR, room_id), ("ONEIRON_HARNESS", "antigravity")];
    if let Some(session) = session {
        env.push((SESSION_VAR, session));
    }
    let mut mcp = home.mcp_with_env(lead, &env, &[]);
    let init = mcp.result(
        "initialize",
        json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "probe", "version": "1" }
        }),
    );
    mcp.tell(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string());
    (mcp, init)
}

fn execute(mcp: &mut Mcp, code: &str) -> (Value, String, Value) {
    let reply = mcp.call("execute", json!({ "code": code }));
    let run = &reply["structuredContent"]["output"];
    assert!(run.is_object(), "{code}: {reply}");
    (
        run["state"].clone(),
        run["output"].as_str().unwrap_or_default().to_string(),
        reply,
    )
}

fn execute_finished(mcp: &mut Mcp, code: &str) -> (String, Value) {
    let (state, output, reply) = execute(mcp, code);
    assert_eq!(
        state, "Finished",
        "execute failed: text={} state={} output={}",
        reply["content"][0]["text"], state, output
    );
    (output, reply)
}

#[test]
fn the_guides_example_through_execute_answers_for_a_leads_own_key_through_its_company_door() {
    let (home, lead, room, plan) = lead_desk();
    let (mut mcp, _) = open_plain_mcp(&home, &lead, &room, None);

    let tools = mcp.tools();
    assert!(
        tools.contains(&"execute".to_string())
            && tools.contains(&"resume".to_string())
            && tools.contains(&"help".to_string())
            && !tools.contains(&"notes_find".to_string()),
        "expected plain Code Mode door, got {tools:?}"
    );

    let (count, _) = execute_finished(&mut mcp, GUIDE_EXAMPLE_COUNT);
    assert_eq!(count, "1");

    let (picked_text, _) = execute_finished(&mut mcp, GUIDE_EXAMPLE_PICKED);
    let picked: Value = serde_json::from_str(&picked_text).expect("picked JSON");
    let number = home.number(&lead, &plan, "notes.list", json!({}));
    assert_eq!(picked, json!([{ "id": number, "title": "Orchard plan" }]));
}

#[test]
fn the_same_example_answers_in_the_session_its_hook_started_and_gives_no_second_start() {
    let (home, lead, room, _) = lead_desk();
    let session = "wonder-hook-session-1";
    let start = open_hook_start(&home, &lead, &room, session);
    assert!(
        start.contains("Orchard plan"),
        "hook start missing plan: {start}"
    );

    let (mut mcp, init) = open_plain_mcp(&home, &lead, &room, Some(session));
    let instructions = init["instructions"].as_str().unwrap_or_default();
    assert!(
        !instructions.contains(host_mcp::DOOR_START),
        "initialize gave a second start: {instructions}"
    );

    let (count, reply) = execute_finished(&mut mcp, GUIDE_EXAMPLE_COUNT);
    assert_eq!(count, "1");
    assert_eq!(reply["content"][0]["text"], "1");
    assert_eq!(
        reply["content"].as_array().map(Vec::len),
        Some(1),
        "execute reply carried a second start: {reply}"
    );
    assert!(
        reply["structuredContent"]
            .get(host_mcp::START_FIELD)
            .is_none(),
        "execute structuredContent carried a second start: {reply}"
    );
}

#[test]
fn every_verb_named_in_the_row_answers_through_execute_on_that_road() {
    let (home, lead, room, _) = lead_desk();
    let session = "wonder-verbs-session-1";
    let _ = open_hook_start(&home, &lead, &room, session);
    let (mut mcp, _) = open_plain_mcp(&home, &lead, &room, Some(session));

    // Notes read verbs: notes.list and notes.kind.list
    let (listed, _) = execute_finished(
        &mut mcp,
        r#"const all = await notes.list({});
const kinds = await notes.kind.list({});
finish(JSON.stringify({ count: all.length, hasPlan: kinds.some((k) => k.kind === "plan") }));"#,
    );
    let listed: Value = serde_json::from_str(&listed).expect("listed JSON");
    assert_eq!(listed, json!({ "count": 1, "hasPlan": true }));

    // help from a program (both default and one verb's fields)
    let (helped, _) = execute_finished(
        &mut mcp,
        r#"const all = await help();
const one = await help("notes.find");
finish(JSON.stringify({
  hasGuide: all.includes("Code Mode:"),
  hasWords: one.includes("\"words\"")
}));"#,
    );
    let helped: Value = serde_json::from_str(&helped).expect("help JSON");
    assert_eq!(helped, json!({ "hasGuide": true, "hasWords": true }));

    // A write the lead may make (notes.create) and a read confirming it persisted
    let (created, _) = execute_finished(
        &mut mcp,
        r#"await notes.create({
  kind: "observation",
  title: "Quince note",
  text: "Blossomed early.",
  tags: [],
  about: [],
  source: "Generated",
  written_from: [],
  origin: null,
  overrides: { extraction: null, level: null, retention: null, archive_after_days: null }
});
const again = await notes.find({ words: "Quince", count: 5 });
finish(JSON.stringify(again.map(({ note }) => note.title)));"#,
    );
    let created: Value = serde_json::from_str(&created).expect("created JSON");
    assert_eq!(created, json!(["Quince note"]));

    // Prefix-overlapping verb and sub-verb both callable as dotted functions
    //    (`tasks.ask` and `tasks.ask.withdraw`, alongside `talk.session.ingest` / `.keep`).
    let create_task = with(&task("Inspect the gate"), json!({ "open_to_take": true }));
    let owner_id = home.first_person();
    let colliding = format!(
        r#"const made = await tasks.create({create_task});
await tasks.take({{ task: made.task }});
const asked = await tasks.ask({{
  task: made.task,
  spec: {{
    what: "Proceed?",
    options: [{{ id: "yes", then: "continue" }}],
    rec: null,
    who: [{owner_id}],
    need: 1,
    decide: "First",
    until: null,
    default: "Hold",
    consult: false
  }}
}});
const withdrawn = await tasks.ask.withdraw({{ task: asked.asked.ask }});
finish(JSON.stringify({{
  state: withdrawn.state,
  askFn: typeof tasks.ask,
  withdrawFn: typeof tasks.ask.withdraw,
  ingestFn: typeof talk.session.ingest,
  keepFn: typeof talk.session.ingest.keep
}}));"#
    );
    let (colliding_out, _) = execute_finished(&mut mcp, &colliding);
    let colliding_val: Value = serde_json::from_str(&colliding_out).expect("colliding JSON");
    assert_eq!(
        colliding_val,
        json!({
            "state": "Withdrawn",
            "askFn": "function",
            "withdrawFn": "function",
            "ingestFn": "function",
            "keepFn": "function"
        })
    );
}

#[test]
fn a_program_that_throws_still_traps_with_host_code_guest_trapped() {
    let (home, lead, room, _) = lead_desk();
    let session = "wonder-throw-session-1";
    let _ = open_hook_start(&home, &lead, &room, session);
    let (mut mcp, _) = open_plain_mcp(&home, &lead, &room, Some(session));

    let (state, output, reply) = execute(&mut mcp, r#"throw new Error("deliberate boom");"#);
    assert_eq!(
        state,
        json!({ "Failed": { "word": "host.code_guest_trapped" } }),
        "{reply}"
    );
    assert!(
        output.contains("Error: deliberate boom"),
        "expected error message in output, got: {output}"
    );
    assert_eq!(reply["isError"], true, "{reply}");
    let text_reply = reply["content"][0]["text"].as_str().unwrap_or_default();
    assert!(
        text_reply.contains("state: Failed")
            && text_reply.contains("word: host.code_guest_trapped")
            && text_reply.contains("Error: deliberate boom"),
        "{text_reply}"
    );

    // An unknown identifier still traps with host.code_guest_trapped.
    let (state, output, reply) = execute(&mut mcp, r#"await noSuchPack.find({});"#);
    assert_eq!(
        state,
        json!({ "Failed": { "word": "host.code_guest_trapped" } }),
        "{reply}"
    );
    assert!(
        output.contains("ReferenceError"),
        "expected ReferenceError in output, got: {output}"
    );
}

#[test]
fn cm1_mcp_surface_live_throw_and_missing_field_surface_error_in_content_text() {
    let (home, lead, _, _) = lead_desk();
    // Keep the structured copy for comparison even when the refusal includes a whole schema.
    let mut mcp = home.mcp(&lead, &[]);

    // The live door walks the pack's execute form, including the saved source alternatives.
    let listing = mcp.result("tools/list", json!({}));
    let tools = listing["tools"].as_array().unwrap();
    let tool = tools.iter().find(|t| t["name"] == "execute").unwrap();
    let schema = &tool["inputSchema"];
    assert!(schema["properties"]["source"].is_object(), "{schema}");
    assert_eq!(schema["required"], json!([]));

    // The missing `words` field makes the guest throw an uncaught Denied.
    let (state, output, reply) = execute(&mut mcp, "await notes.find({});");
    assert!(state.get("Failed").is_some(), "{reply}");
    assert_eq!(reply["isError"], true, "{reply}");
    assert!(output.contains("words"), "{output}");
    let text_reply = text(&reply["content"][0]["text"]);
    assert!(text_reply.contains("state: Failed"), "{text_reply}");
    assert!(text_reply.contains("missing field `words`"), "{text_reply}");
    assert!(text_reply.contains(&output), "{text_reply}");
}
