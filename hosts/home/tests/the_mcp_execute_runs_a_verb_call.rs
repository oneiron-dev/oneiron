use crate::kept::{Desk, words};
use host_node::hook::{ROOM_VAR, SESSION_VAR};
use proofs_host::kit::list;
use proofs_host::mcp::Mcp;
use proofs_host::program::{Home, fed, said, task, text, with};
use serde_json::{Value, json};

fn lead_desk() -> (Desk, Value) {
    let desk = Desk::in_home(Home::with(&["notes", "talk", "tasks", "board", "codemode"]));
    desk.home.plans();
    let plan = desk.home.note_by(
        &desk.seat,
        "plan",
        "Orchard plan",
        "Prune before frost.",
        &[],
    );
    (desk, plan["note"].clone())
}

// Plain company door, no --full. An existing hook session must suppress MCP's own start.
fn plain(desk: &Desk, session: Option<&str>) -> Mcp {
    let Desk { home, seat, room } = desk;
    let mut env = vec![(ROOM_VAR, text(room)), ("ONEIRON_HARNESS", "antigravity")];
    if let Some(id) = session {
        let mut start = home.hook(seat, room, &["start"]);
        start.env("ONEIRON_HARNESS", "antigravity");
        let event = json!({"session_id":id,"prompt":"check the plan"});
        let shown = said(fed(&mut start, event.to_string().as_bytes()));
        assert!(shown.contains("Orchard plan"), "{shown}");
        env.push((SESSION_VAR, id));
    }
    let mut mcp = home.mcp_with_env(seat, &env, &[]);
    let init = mcp.result(
        "initialize",
        json!({
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"probe","version":"1"}
        }),
    );
    mcp.tell(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    if session.is_some() {
        assert!(!text(&init["instructions"]).contains(host_mcp::DOOR_START));
    }
    mcp
}

#[track_caller]
fn finished(mcp: &mut Mcp, code: &str, expected: Value) -> Value {
    let reply = mcp.call("execute", json!({"code":code}));
    let run = &reply["structuredContent"]["output"];
    assert_eq!(run["state"], "Finished", "{code}: {reply}");
    let output = text(&run["output"]);
    assert_eq!(
        serde_json::from_str::<Value>(output).unwrap(),
        expected,
        "{code}"
    );
    reply
}

#[test]
fn the_guides_example_through_execute_answers_for_a_leads_own_key_through_its_company_door() {
    let find = r#"const found = await notes.find({ words: "plan", count: 5 });
const picked = found.map(({ note }) => ({ id: note.note, title: note.title }));"#;
    let count = format!("{find}\nfinish(JSON.stringify(picked.length));");
    let (desk, plan) = lead_desk();
    let mut mcp = plain(&desk, None);
    let tools = mcp.tools();
    for name in ["execute", "resume", "help"] {
        assert!(tools.iter().any(|t| t == name), "{tools:?}");
    }
    assert!(!tools.iter().any(|t| t == "notes_find"), "{tools:?}");
    let reply = finished(&mut mcp, &count, json!(1));
    assert_eq!(reply["structuredContent"]["output"]["output"], "1");
    let id = desk.home.number(&desk.seat, &plan, "notes.list", json!({}));
    let picked = format!("{find}\nfinish(JSON.stringify(picked));");
    finished(&mut mcp, &picked, json!([{"id":id,"title":"Orchard plan"}]));

    let (other, _) = lead_desk();
    let mut session = plain(&other, Some("wonder-hook-session-1"));
    let reply = finished(&mut session, &count, json!(1));
    assert_eq!(reply["structuredContent"]["output"]["output"], "1");
    assert_eq!(list(&reply["content"]).len(), 1);
    assert_eq!(reply["content"][0]["text"], "1");
    assert!(
        reply["structuredContent"]
            .get(host_mcp::START_FIELD)
            .is_none()
    );
}

#[test]
fn every_verb_named_in_the_row_answers_through_execute_on_that_road() {
    let (desk, _) = lead_desk();
    let mut mcp = plain(&desk, Some("wonder-verbs-session-1"));
    let list = r#"const all = await notes.list({});
const kinds = await notes.kind.list({});
finish(JSON.stringify({ count: all.length, hasPlan: kinds.some(k => k.kind === "plan") }));"#;
    finished(&mut mcp, list, json!({"count":1,"hasPlan":true}));
    let help = r#"const all = await help();
const one = await help("notes.find");
finish(JSON.stringify({hasGuide: all.includes("Code Mode:"), hasWords: one.includes("words")}));"#;
    finished(&mut mcp, help, json!({"hasGuide":true,"hasWords":true}));
    let write = r#"await notes.create({
  kind: "observation", title: "Quince note", text: "Blossomed early.",
  tags: [], about: [], source: "Generated", written_from: [], origin: null,
  overrides: { extraction: null, level: null, retention: null, archive_after_days: null }
});
const again = await notes.find({ words: "Quince", count: 5 });
finish(JSON.stringify(again.map(({ note }) => note.title)));"#;
    finished(&mut mcp, write, json!(["Quince note"]));

    let owner = desk.home.first_person();
    let task = with(&task("Inspect the gate"), json!({"open_to_take":true}));
    let spec = json!({
        "what":"Proceed?","options":[{"id":"yes","then":"continue"}],
        "rec":null,"who":[owner],"need":1,"decide":"First",
        "until":null,"default":"Hold","consult":false
    });
    let collision = format!(
        r#"const made = await tasks.create({task});
await tasks.take({{ task: made.task }});
const asked = await tasks.ask({{ task: made.task, spec: {spec} }});
const withdrawn = await tasks.ask.withdraw({{ task: asked.asked.ask }});
finish(JSON.stringify([
  withdrawn.state, typeof tasks.ask, typeof tasks.ask.withdraw,
  typeof talk.session.ingest, typeof talk.session.ingest.keep
]));"#
    );
    finished(
        &mut mcp,
        &collision,
        json!(["Withdrawn", "function", "function", "function", "function"]),
    );
}

#[test]
fn a_program_that_throws_still_traps_with_host_code_guest_trapped() {
    let (desk, _) = lead_desk();
    let mut mcp = plain(&desk, Some("wonder-throw-session-1"));
    for (code, reason) in [
        (
            r#"throw new Error("deliberate boom");"#,
            "Error: deliberate boom",
        ),
        ("await noSuchPack.find({});", "ReferenceError"),
    ] {
        let reply = mcp.call("execute", json!({"code":code}));
        let run = &reply["structuredContent"]["output"];
        let trap = "host.code_guest_trapped";
        assert_eq!(run["state"], json!({"Failed":{"word":trap}}), "{reply}");
        assert!(text(&run["output"]).contains(reason));
        assert_eq!(reply["isError"], true);
        let shown = text(&reply["content"][0]["text"]);
        words(
            shown,
            &["state: Failed", "word: host.code_guest_trapped", reason],
            &[],
        );
    }
}

#[test]
fn cm1_mcp_surface_live_throw_and_missing_field_surface_error_in_content_text() {
    let (desk, _) = lead_desk();
    let mut mcp = desk.home.mcp(&desk.seat, &[]);
    let listing = mcp.result("tools/list", json!({}));
    let tools = list(&listing["tools"]);
    let tool = tools.iter().find(|t| t["name"] == "execute").unwrap();
    let schema = &tool["inputSchema"];
    assert!(schema["properties"]["source"].is_object(), "{schema}");
    assert_eq!(schema["required"], json!([]));

    let reply = mcp.call("execute", json!({"code":"await notes.find({});"}));
    let run = &reply["structuredContent"]["output"];
    assert!(run["state"].get("Failed").is_some(), "{reply}");
    assert_eq!(reply["isError"], true);
    let output = text(&run["output"]);
    assert!(output.contains("words"));
    let shown = text(&reply["content"][0]["text"]);
    words(
        shown,
        &["state: Failed", "missing field `words`", output],
        &[],
    );
}

#[test]
fn a_read_through_execute_carries_the_receipt_its_call_asked_for() {
    let (desk, _) = lead_desk();
    let mut mcp = plain(&desk, None);
    let mut receipt = |named: Option<&str>| {
        let mut args = json!({"code":"finish(String((await notes.list({})).length));"});
        if let Some(named) = named {
            args["receipt"] = json!(named);
        }
        let reply = mcp.call("execute", args);
        assert_eq!(reply["content"][0]["text"], "1", "{reply}");
        reply["structuredContent"].get("receipt").cloned()
    };
    let minimal = receipt(None).unwrap();
    assert_eq!(minimal["end"], "Applied");
    assert!(minimal["id"].is_string());
    assert_eq!(minimal["actor"]["kind"], "Person");
    assert_eq!(minimal.as_object().unwrap().len(), 3, "{minimal}");
    assert!(minimal.to_string().len() < 256, "{minimal}");
    assert_eq!(receipt(Some("none")), None);

    let full = receipt(Some("full")).unwrap();
    assert_eq!(full["actor"], minimal["actor"]);
    assert!(full["place"].is_object(), "{full}");
    for row in list(&full["changed"]) {
        let key = text(&row["key"]);
        assert!(
            key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{row}"
        );
    }
}
