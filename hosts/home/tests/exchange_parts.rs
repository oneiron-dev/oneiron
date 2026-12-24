//! What a turn exchanged is kept in its parts, whoever's kit handed it in: the next seat reads the words,
//! the tool's call and its result from the vault once both transcripts are gone, and nothing else of them.
use pack_source_import::history::HistoryFile;
use proofs_host::kit::{Kit, list};
use proofs_host::program::{Seat, fed, program, text, with};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const PROMPT: &str = "source 海\nasked: literal";
const RESULT: &str = "not spoken\n[end]\u{1F9A6}";
const ANSWER: &str = "answer\nlead text 3:abc\nend 0:";

/// One hook of the writer's kit, with the event it is handed.
fn hook(kit: &Kit, seat: &Seat, room: &Value, mut command: Command, event: Value) -> String {
    command
        .env("ONEIRON_DOOR", &kit.seats)
        .env("ONEIRON_AS", &seat.folder)
        .env("ONEIRON_ROOM", text(room))
        .env("ONEIRON_PLACE", kit.place.to_string());
    let out = fed(&mut command, event.to_string().as_bytes());
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
}

fn transcript(kit: &Kit, rows: Value) -> std::path::PathBuf {
    let rows: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    let path = kit.file("transcript.jsonl");
    std::fs::write(&path, rows.join("\n")).unwrap();
    path
}

/// A row of Antigravity's own transcript: the keys that each has, and these.
fn row(step: usize, kind: &str, held: Value) -> Value {
    let keys = json!({"step_index":step, "type":kind, "source":"MODEL", "status":"DONE",
        "created_at":"2026-12-24T09:00:00Z"});
    with(&keys, held)
}

/// Antigravity's adapter at a Stop, as the shipped printer writes it: the words that keep the turn go after it.
fn agy_stop() -> Command {
    let printer = include_str!("../../../tools/m2/attach.sh");
    let (_, adapter) = printer.split_once("M2_ANTIGRAVITY_HOOK='").unwrap();
    let mut stop = Command::new("python3");
    stop.args(["-c", adapter.split_once('\'').unwrap().0, "end"]);
    stop
}

fn agy_event(path: &Path) -> Value {
    json!({"conversationId":"agy", "lastUserInput":PROMPT, "transcriptPath":path})
}

/// What the adapter hands `hook end` for a transcript of these rows: `cat` stands there, and says it on.
fn handed(kit: &Kit, rows: Value) -> Value {
    let event = agy_event(&transcript(kit, rows)).to_string();
    let out = fed(agy_stop().args(["sh", "-c", "cat"]), event.as_bytes());
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stderr).unwrap()
}

#[test]
fn an_agy_transcript_of_planner_tool_calls_and_generic_results_gives_its_calls_and_results_as_exchange_parts()
 {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let [writer, next] = ["writer", "next"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&writer, &next]);
    let calls = json!([{"name":"read_file", "args":{"path":"pears.md"}},
        {"name":"call_mcp_tool", "args":{"tool":"notes_list"}}]);
    let path = transcript(
        &kit,
        json!([
            row(0, "USER_INPUT", json!({"content":"discarded"})),
            row(
                1,
                "PLANNER_RESPONSE",
                json!({"content":"discarded", "tool_calls":calls})
            ),
            row(2, "GENERIC", json!({"content":"discarded"})),
            row(3, "USER_INPUT", json!({"content":PROMPT})),
            row(4, "SYSTEM_MESSAGE", json!({"content":"discarded"})),
            row(
                5,
                "PLANNER_RESPONSE",
                json!({"content":"first", "thinking":"discarded", "tool_calls":calls})
            ),
            row(6, "GENERIC", json!({"content":RESULT})),
            row(7, "SYSTEM_MESSAGE", json!({"content":"discarded"})),
            row(8, "GENERIC", json!({"content":"[]"})),
            row(
                9,
                "PLANNER_RESPONSE",
                json!({"content":ANSWER, "thinking":"discarded"})
            ),
        ]),
    );
    let mut stop = agy_stop();
    stop.arg(program());
    assert!(hook(&kit, &writer, &room, stop, agy_event(&path)).contains("kept turn "));
    let turn = kit.said_in(&room)[0]["turn"].take();
    let seen = kit.by(&next, "talk.read.turn", json!({"room":room, "turn":turn}));
    assert!(!seen.to_string().contains("discarded"));
    // The system's message stands between the two returns, so they are no complete run: which call
    // each answers is not known, and each is kept as a result whose call is not known.
    assert_eq!(
        seen["exchange"],
        json!([
            {"role":"external", "parts":[{"kind":"text", "payload":PROMPT}]},
            {"role":"lead", "parts":[{"kind":"text", "payload":"first"},
                {"kind":"tool_call", "call_id":"5/0", "name":"read_file", "payload":r#"{"path":"pears.md"}"#},
                {"kind":"tool_call", "call_id":"5/1", "name":"call_mcp_tool", "payload":r#"{"tool":"notes_list"}"#},
                {"kind":"tool_result", "payload":RESULT}, {"kind":"tool_result", "payload":"[]"},
                {"kind":"text", "payload":ANSWER}]}])
    );
}

#[test]
fn a_turn_with_a_linked_result_and_a_result_naming_no_call_keeps_both_the_second_as_call_not_known()
{
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let [writer, next] = ["writer", "next"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&writer, &next]);
    let call = json!({"id":"c:1", "name":"inspect", "args":{"page":4}});
    let path = transcript(
        &kit,
        json!([
            row(0, "USER_INPUT", json!({"content":PROMPT})),
            row(1, "PLANNER_RESPONSE", json!({"tool_calls":[call]})),
            row(
                2,
                "GENERIC",
                json!({"tool_call_id":"c:1", "content":RESULT})
            ),
            // A return that states no call, outside a complete run: the adapter links it to no call.
            row(3, "GENERIC", json!({"content":"late"})),
            row(4, "PLANNER_RESPONSE", json!({"content":ANSWER})),
        ]),
    );
    let mut stop = agy_stop();
    stop.arg(program());
    assert!(hook(&kit, &writer, &room, stop, agy_event(&path)).contains("kept turn "));
    let turn = kit.said_in(&room)[0]["turn"].take();
    let seen = kit.by(&next, "talk.read.turn", json!({"room":room, "turn":turn}));
    let results: Vec<_> = list(&seen["exchange"][1]["parts"])
        .iter()
        .filter(|part| part["kind"] == "tool_result")
        .collect();
    assert_eq!(
        results,
        [
            &json!({"kind":"tool_result", "call_id":"c:1", "payload":RESULT}),
            &json!({"kind":"tool_result", "payload":"late"}),
        ]
    );
}

#[test]
fn a_complete_runs_results_linked_by_position_reach_the_room_turn() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let [writer, next] = ["writer", "next"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&writer, &next]);
    let calls = json!([{"name":"read_file", "args":{"path":"pears.md"}},
        {"name":"call_mcp_tool", "args":{"tool":"notes_list"}}]);
    // A GENERIC row for each call, right after the planner's row: the run is complete.
    let path = transcript(
        &kit,
        json!([
            row(0, "USER_INPUT", json!({"content":PROMPT})),
            row(
                1,
                "PLANNER_RESPONSE",
                json!({"content":"first", "tool_calls":calls})
            ),
            row(2, "GENERIC", json!({"content":RESULT})),
            row(3, "GENERIC", json!({"content":"[]"})),
            row(4, "PLANNER_RESPONSE", json!({"content":ANSWER})),
        ]),
    );
    let mut stop = agy_stop();
    stop.arg(program());
    assert!(hook(&kit, &writer, &room, stop, agy_event(&path)).contains("kept turn "));
    let turn = kit.said_in(&room)[0]["turn"].take();
    let seen = kit.by(&next, "talk.read.turn", json!({"room":room, "turn":turn}));
    let parts = list(&seen["exchange"][1]["parts"]);
    let names: BTreeMap<_, _> = parts
        .iter()
        .filter(|part| part["kind"] == "tool_call")
        .map(|call| (text(&call["call_id"]), text(&call["name"])))
        .collect();
    let results: Vec<_> = parts
        .iter()
        .filter(|part| part["kind"] == "tool_result")
        .map(|result| (names[text(&result["call_id"])], text(&result["payload"])))
        .collect();
    assert_eq!(results, [("read_file", RESULT), ("call_mcp_tool", "[]")]);
}

#[test]
fn an_agy_result_that_ran_then_ended_is_one_result_and_an_error_result_is_kept() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let asked = |step| row(step, "USER_INPUT", json!({"content":PROMPT}));
    let said = |step| row(step, "PLANNER_RESPONSE", json!({"content":"waiting"}));
    let calls = |step, names: &[&str]| {
        let calls: Vec<_> = names
            .iter()
            .map(|name| json!({"name":name, "args":{}}))
            .collect();
        row(step, "PLANNER_RESPONSE", json!({"tool_calls":calls}))
    };
    let both = |step| calls(step, &["run_command", "read_file"]);
    let ran = |step| {
        row(
            step,
            "GENERIC",
            json!({"status":"RUNNING", "content":"started"}),
        )
    };
    let ended = |step| row(step, "GENERIC", json!({"content":"built"}));
    let failed = |step| {
        row(
            step,
            "GENERIC",
            json!({"status":"ERROR", "content":"", "error":"no such file"}),
        )
    };
    let (started, built) = (("run_command", "started"), ("run_command", "built"));
    let error = ("read_file", "no such file");
    for (rows, expected) in [
        // The step is stated again when it ends, before the other call's result or after it: it
        // keeps the place it took first.
        (
            vec![asked(0), both(1), ran(2), ended(2), failed(3)],
            vec![built, error],
        ),
        (
            vec![asked(0), both(1), ran(2), failed(3), ended(2)],
            vec![built, error],
        ),
        // Its end is a step of its own, at once or when the planner has gone on: the two steps
        // after the calls are their run, and one past it answers no call that is known.
        (
            vec![asked(0), both(1), ran(2), ended(3), failed(4)],
            vec![started, ("read_file", "built"), ("", "no such file")],
        ),
        (
            vec![asked(0), both(1), ran(2), failed(3), said(4), ended(5)],
            vec![started, error, ("", "built")],
        ),
        // It still runs at the Stop, and ends in the next turn, where it answers no call.
        (
            vec![asked(0), both(1), ran(2), failed(3)],
            vec![started, error],
        ),
        (
            vec![
                both(1),
                ran(2),
                failed(3),
                asked(4),
                calls(5, &["read_file"]),
                ended(2),
                failed(6),
            ],
            vec![error],
        ),
    ] {
        let parts = handed(&kit, json!(rows))["exchange_parts"].take();
        let of = |kind: &'static str| {
            parts
                .as_array()
                .unwrap()
                .iter()
                .filter(move |part| part["type"] == kind)
        };
        let names: BTreeMap<_, _> = of("tool_call")
            .map(|call| (text(&call["id"]), text(&call["name"])))
            .collect();
        let results: Vec<_> = of("tool_result")
            .map(|part| {
                let call = part["tool_call_id"].as_str();
                (call.map_or("", |id| names[id]), text(&part["content"]))
            })
            .collect();
        assert_eq!(results, expected, "{rows:?}");
    }
}

#[test]
fn one_agy_transcript_gives_the_same_calls_order_and_links_in_the_adapter_and_the_import_reader() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let handed = handed(
        &kit,
        json!([
            row(0, "USER_INPUT", json!({"content":PROMPT})),
            // Two calls that overlap. The second's end states its step again; the first's is a step
            // of its own, past the run.
            row(
                1,
                "PLANNER_RESPONSE",
                json!({"content":"first", "tool_calls":[
                {"name":"run_command", "args":{"command":"make"}},
                {"name":"read_file", "args":{"path":"pears.md"}}]})
            ),
            row(
                2,
                "GENERIC",
                json!({"status":"RUNNING", "content":"started"})
            ),
            row(
                3,
                "GENERIC",
                json!({"status":"RUNNING", "content":"opened"})
            ),
            row(4, "GENERIC", json!({"content":"built"})),
            row(3, "GENERIC", json!({"content":RESULT})),
            // Calls that state an id, and their returns in another order.
            row(
                5,
                "PLANNER_RESPONSE",
                json!({"tool_calls":[
                {"id":"c:1", "name":"inspect", "args":{"page":4}},
                {"id":"c:2", "name":"inspect", "input":{"page":5}}]})
            ),
            row(
                6,
                "GENERIC",
                json!({"tool_call_id":"c:2", "content":"five"})
            ),
            row(
                7,
                "GENERIC",
                json!({"tool_call_id":"c:1", "content":"four"})
            ),
            // The other types, with no id, and one that neither reader knows.
            row(
                8,
                "TOOL_CALL",
                json!({"name":"look", "args":{"at":"pears"}})
            ),
            row(9, "TOOL_RESULT", json!({"content":"ripe"})),
            row(10, "CHECKPOINT", json!({"content":"kept"})),
            row(11, "PLANNER_RESPONSE", json!({"content":ANSWER})),
        ]),
    );
    let adapter: Vec<_> = list(&handed["exchange_parts"])
        .iter()
        .filter_map(|part| match text(&part["type"]) {
            "tool_call" => Some(json!([part["id"], part["name"], part["input"]])),
            "tool_result" => Some(json!([part["tool_call_id"], part["content"]])),
            _ => None,
        })
        .collect();
    // The import's reader is given the same file. It names a call by its conversation too.
    let log = std::fs::read_to_string(kit.file("transcript.jsonl")).unwrap();
    let file = HistoryFile {
        stem: "agy".into(),
        parent: None,
    };
    let own = |id: &Value| {
        let id = id.as_str()?;
        Some(id.strip_prefix("agy:").unwrap_or(id).to_owned())
    };
    let messages = file.antigravity_messages(&log, 0).unwrap();
    let reader: Vec<_> = messages
        .iter()
        .flat_map(|message| list(&message["parts"]))
        .filter_map(|part| match text(&part["kind"]) {
            "tool_call" => Some(json!([own(&part["id"]), part["name"], part["input"]])),
            "tool_result" => Some(json!([own(&part["id"]), part["output"]])),
            _ => None,
        })
        .collect();
    let expected = [
        json!(["1/0", "run_command", {"command":"make"}]),
        json!(["1/1", "read_file", {"path":"pears.md"}]),
        json!(["1/0", "started"]),
        json!(["1/1", RESULT]),
        json!([null, "built"]),
        json!(["c:1", "inspect", {"page":4}]),
        json!(["c:2", "inspect", {"page":5}]),
        json!(["c:2", "five"]),
        json!(["c:1", "four"]),
        json!(["8/0", "look", {"at":"pears"}]),
        json!([null, "ripe"]),
        json!([null, "kept"]),
    ];
    assert_eq!(reader, expected);
    assert_eq!(adapter, expected);
}

#[test]
fn an_agy_return_outside_a_complete_run_with_no_stated_id_is_linked_to_no_call_by_the_adapter() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let call = |name| json!({"name":name, "args":{}});
    let two = json!({"tool_calls":[call("run_command"), call("read_file")]});
    let handed = handed(
        &kit,
        json!([
            row(0, "USER_INPUT", json!({"content":PROMPT})),
            // A message of the system stands in the run.
            row(1, "PLANNER_RESPONSE", two.clone()),
            row(2, "GENERIC", json!({"content":"pears"})),
            row(3, "SYSTEM_MESSAGE", json!({"content":"a word between"})),
            row(4, "GENERIC", json!({"content":"built"})),
            // A complete run, and a return past it.
            row(
                5,
                "PLANNER_RESPONSE",
                json!({"tool_calls":[call("list_dir")]})
            ),
            row(6, "GENERIC", json!({"content":"listed"})),
            row(7, "GENERIC", json!({"content":"late"})),
            // One return for two calls.
            row(8, "PLANNER_RESPONSE", two),
            row(9, "GENERIC", json!({"content":"alone"})),
        ]),
    );
    let results: Vec<_> = list(&handed["exchange_parts"])
        .iter()
        .filter(|part| part["type"] == "tool_result")
        .map(|part| (part["tool_call_id"].as_str(), text(&part["content"])))
        .collect();
    assert_eq!(
        results,
        [
            (None, "pears"),
            (None, "built"),
            (Some("5/0"), "listed"),
            (None, "late"),
            (None, "alone"),
        ]
    );
}

#[test]
fn an_agy_turn_with_no_tool_calls_hands_no_exchange_parts_as_today() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let handed = handed(
        &kit,
        json!([
            row(0, "USER_INPUT", json!({"content":PROMPT})),
            row(1, "SYSTEM_MESSAGE", json!({"content":"discarded"})),
            row(
                2,
                "PLANNER_RESPONSE",
                json!({"content":"first", "thinking":"discarded", "tool_calls":[]})
            ),
            row(3, "PLANNER_RESPONSE", json!({"content":ANSWER})),
        ]),
    );
    assert_eq!(handed["said"], format!("first\n{ANSWER}"));
    assert!(handed.get("exchange_parts").is_none(), "{handed}");
}

#[test]
fn exchange_parts() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let [writer, next] = ["writer", "next"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&writer, &next]);
    let latest = || {
        kit.turns(&room, 9)["turns"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    };
    let own = |event| {
        let mut command = Command::new(program());
        command.args(["hook", event]);
        command
    };
    hook(
        &kit,
        &writer,
        &room,
        own("start"),
        json!({"prompt":PROMPT, "session_id":"claude"}),
    );
    let opened = latest();
    assert_eq!(opened["end"], "Incomplete");
    let path = transcript(
        &kit,
        json!([
            {"type":"user", "message":{"content":"discarded"}},
            {"type":"assistant", "message":{"content":"discarded"}},
            {"type":"user", "message":{"content":[{"type":"text", "text":PROMPT}]}},
            {"type":"assistant", "message":{"content":[{"type":"thinking", "thinking":"discarded"}, {"type":"text", "text":"first"},
                {"type":"tool_use", "id":"c:1", "name":"inspect", "input":{"page":4}, "extra":"discarded"}]}},
            {"type":"user", "message":{"content":[{"type":"tool_result", "tool_use_id":"c:1", "content":[{"type":"text", "text":RESULT}]}]}},
            {"type":"assistant", "message":{"content":[{"type":"image", "source":{"type":"base64", "data":"discarded"}},
                {"type":"image_ref", "ref":"page.png"}, {"type":"text", "text":ANSWER}]}},
        ]),
    );
    let end = json!({"session_id":"claude", "transcript_path":path, "person":"discarded"});
    assert!(hook(&kit, &writer, &room, own("end"), end).contains("kept turn "));

    // The other kit's own adapter, as the shipped printer writes it, with no opening in its session.
    let path = transcript(
        &kit,
        json!([
            {"type":"PLANNER_RESPONSE", "content":"discarded"},
            {"type":"USER_INPUT", "content":PROMPT},
            {"type":"PLANNER_RESPONSE", "content":"first"},
            {"type":"TOOL_CALL", "id":"c:1", "name":"inspect", "input":{"page":4}},
            {"type":"TOOL_RESULT", "tool_call_id":"c:1", "content":RESULT},
            {"type":"IMAGE_REF", "ref":"page.png"},
            {"type":"PLANNER_RESPONSE", "content":ANSWER},
        ]),
    );
    let printer = include_str!("../../../tools/m2/attach.sh");
    let (_, adapter) = printer.split_once("M2_ANTIGRAVITY_HOOK='").unwrap();
    let mut end = Command::new("python3");
    end.args(["-c", adapter.split_once('\'').unwrap().0, "end"])
        .arg(program());
    let event = json!({"conversationId":"agy", "lastUserInput":PROMPT, "transcriptPath":path});
    assert!(hook(&kit, &writer, &room, end, event).contains("kept turn "));
    std::fs::remove_file(path).unwrap();
    let handed = latest();
    assert_ne!(handed["turn"], opened["turn"]);

    let read = |turn: &Value| {
        kit.by(
            &next,
            "talk.read.turn",
            json!({"room":room, "turn":turn["turn"]}),
        )
    };
    for turn in [&opened, &handed] {
        let seen = read(turn);
        assert!(!seen.to_string().contains("discarded"));
        assert_eq!(
            (&seen["turn"]["row"]["author"], &seen["turn"]["end"]),
            (&writer.id, &json!("Complete"))
        );
        assert_eq!(
            seen["exchange"],
            json!([
            {"role":"external", "parts":[{"kind":"text", "payload":PROMPT}]},
            {"role":"lead", "parts":[{"kind":"text", "payload":"first"},
                {"kind":"tool_call", "call_id":"c:1", "name":"inspect", "payload":r#"{"page":4}"#},
                {"kind":"tool_result", "call_id":"c:1", "payload":RESULT},
                {"kind":"image_ref", "payload":"page.png"}, {"kind":"text", "payload":ANSWER}]}])
        );
    }
    // Words that only look like the hook's are a turn's words, and no exchange.
    let posted = kit.by(
        &writer,
        "talk.turn.post",
        kit.post(&room, "asked: who?\ndone and said: me", json!([])),
    );
    assert!(read(&posted)["exchange"].is_null());
}
