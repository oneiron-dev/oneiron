use pack_source_import::history::HistoryFile;
use proofs_host::kit::{Kit, list, words};
use proofs_host::program::{Seat, fed, program, text, with};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

const PROMPT: &str = "source 海\nasked: literal";
const RESULT: &str = "not spoken\n[end]\u{1F9A6}";
const ANSWER: &str = "answer\nlead text 3:abc\nend 0:";

fn hook(kit: &Kit, seat: &Seat, room: &Value, mut command: Command, event: Value) -> String {
    command
        .env("ONEIRON_DOOR", &kit.seats)
        .env("ONEIRON_AS", &seat.folder)
        .env("ONEIRON_ROOM", text(room))
        .env("ONEIRON_PLACE", kit.place.to_string());
    let out = fed(&mut command, event.to_string().as_bytes());
    assert!(out.status.success(), "{out:?}");
    String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
}

fn transcript(folder: &Path, rows: &[Value]) -> PathBuf {
    let path = folder.join("transcript.jsonl");
    let lines = rows.iter().map(Value::to_string).collect::<Vec<_>>();
    fs::write(&path, lines.join("\n")).unwrap();
    path
}

fn row(step: usize, kind: &str, held: Value) -> Value {
    let keys = json!({"step_index":step, "type":kind, "source":"MODEL", "status":"DONE",
        "created_at":"2026-12-24T09:00:00Z"});
    with(&keys, held)
}

pub(super) fn agy_adapter() -> &'static str {
    let printer = include_str!("../../../tools/m2/attach.sh");
    let (_, adapter) = printer.split_once("M2_ANTIGRAVITY_HOOK='").unwrap();
    adapter.split_once("'\n").unwrap().0
}

fn agy_stop() -> Command {
    let mut stop = Command::new("python3");
    stop.args(["-c", agy_adapter(), "end"]);
    stop
}

fn agy_event(path: &Path) -> Value {
    json!({"conversationId":"agy", "lastUserInput":PROMPT, "transcriptPath":path})
}

fn ask(step: usize) -> Value {
    row(step, "USER_INPUT", json!({"content":PROMPT}))
}
fn say(step: usize, content: &str) -> Value {
    row(step, "PLANNER_RESPONSE", json!({"content":content}))
}
fn plan(step: usize, body: Value) -> Value {
    row(step, "PLANNER_RESPONSE", body)
}
fn back(step: usize, content: &str) -> Value {
    row(step, "GENERIC", json!({"content":content}))
}
fn request(step: usize, names: &[&str]) -> Value {
    let calls: Vec<_> = names
        .iter()
        .map(|name| json!({"name":name,"args":{}}))
        .collect();
    plan(step, json!({"tool_calls":calls}))
}

fn handed(path: &Path) -> Value {
    let event = agy_event(path).to_string();
    let out = fed(agy_stop().args(["sh", "-c", "cat"]), event.as_bytes());
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stderr).unwrap()
}

fn room() -> (Kit, Seat, Seat, Value) {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let [writer, next] = ["writer", "next"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&writer, &next]);
    (kit, writer, next, room)
}

fn keep(kit: &Kit, writer: &Seat, room: &Value, rows: &[Value]) {
    let path = transcript(kit.machine.folder(), rows);
    let mut stop = agy_stop();
    stop.arg(program());
    assert!(hook(kit, writer, room, stop, agy_event(&path)).contains("kept turn "));
    fs::remove_file(path).unwrap();
}

fn seen(rows: &[Value], full: &[Value]) -> Value {
    let (kit, writer, next, room) = room();
    if !full.is_empty() {
        write_full(kit.machine.folder(), full);
    }
    keep(&kit, &writer, &room, rows);
    let turn = kit.said_in(&room)[0]["turn"].take();
    let seen = kit.by(&next, "talk.read.turn", json!({"room":room,"turn":turn}));
    assert_eq!(seen["turn"]["row"]["author"], writer.id);
    assert_eq!(seen["turn"]["end"], "Complete");
    assert!(!seen.to_string().contains("discarded"));
    assert_eq!(
        seen["exchange"][0],
        json!({"role":"external","parts":[{"kind":"text","payload":PROMPT}]})
    );
    seen
}

fn write_full(folder: &Path, full: &[Value]) {
    let path = transcript(folder, full);
    fs::rename(path, folder.join("transcript_full.jsonl")).unwrap();
}

#[test]
fn a_break_between_results_prevents_position_based_linking() {
    let calls = json!([
        {"name":"read_file","args":{"path":"pears.md"}},
        {"name":"call_mcp_tool","args":{"tool":"notes_list"}}
    ]);
    let first = |step| {
        plan(
            step,
            json!({"content":"first","thinking":"discarded","tool_calls":calls}),
        )
    };
    let discarded = |step| row(step, "SYSTEM_MESSAGE", json!({"content":"discarded"}));
    let interrupted = [
        row(0, "USER_INPUT", json!({"content":"discarded"})),
        plan(1, json!({"content":"discarded","tool_calls":calls})),
        back(2, "discarded"),
        ask(3),
        discarded(4),
        first(5),
        back(6, RESULT),
        discarded(7),
        back(8, "[]"),
        plan(9, json!({"content":ANSWER,"thinking":"discarded"})),
    ];
    let complete = [
        ask(0),
        first(1),
        back(2, RESULT),
        back(3, "[]"),
        say(4, ANSWER),
    ];
    for (rows, id, links) in [(&complete[..], "1", true), (&interrupted[..], "5", false)] {
        let seen = seen(rows, &[]);
        let mut lead = json!({"role":"lead","parts":[
            {"kind":"text","payload":"first"},
            {"kind":"tool_call","call_id":format!("{id}/0"),"name":"read_file","payload":r#"{"path":"pears.md"}"#},
            {"kind":"tool_call","call_id":format!("{id}/1"),"name":"call_mcp_tool","payload":r#"{"tool":"notes_list"}"#},
            {"kind":"tool_result","payload":RESULT},
            {"kind":"tool_result","payload":"[]"},
            {"kind":"text","payload":ANSWER}
        ]});
        if links {
            lead["parts"][3]["call_id"] = json!("1/0");
            lead["parts"][4]["call_id"] = json!("1/1");
        }
        assert_eq!(list(&seen["exchange"]).len(), 2);
        assert_eq!(seen["exchange"][1], lead);
    }
}

#[test]
fn the_room_keeps_linked_unlinked_and_injected_steps_distinct() {
    let call = json!({"id":"c:1","name":"inspect","args":{"page":4}});
    let explicit = [
        ask(0),
        plan(1, json!({"tool_calls":[call]})),
        row(2, "GENERIC", json!({"tool_call_id":"c:1","content":RESULT})),
        back(3, "late"),
        say(4, ANSWER),
    ];
    let results = seen(&explicit, &[]);
    assert_eq!(
        results["exchange"][1]["parts"],
        json!([
            {"kind":"tool_call","call_id":"c:1","name":"inspect","payload":r#"{"page":4}"#},
            {"kind":"tool_result","call_id":"c:1","payload":RESULT},
            {"kind":"tool_result","payload":"late"},
            {"kind":"text","payload":ANSWER}
        ])
    );

    let read = json!({"name":"read_file","args":{"path":"pears.md"}});
    let injected = [
        row(
            0,
            "USER_INPUT",
            json!({"source":"USER_EXPLICIT","content":PROMPT}),
        ),
        plan(1, json!({"content":"first","tool_calls":[read]})),
        back(2, RESULT),
        row(
            3,
            "USER_INPUT",
            json!({"source":"SYSTEM_SDK","content":"put in by a hook"}),
        ),
        say(4, ANSWER),
    ];
    let turn = seen(&injected, &[]);
    assert!(!turn.to_string().contains("put in by a hook"));
    assert_eq!(
        turn["exchange"][1]["parts"],
        json!([
            {"kind":"text","payload":"first"},
            {"kind":"tool_call","call_id":"1/0","name":"read_file","payload":r#"{"path":"pears.md"}"#},
            {"kind":"tool_result","call_id":"1/0","payload":RESULT},
            {"kind":"text","payload":ANSWER}
        ])
    );
}

fn adapter_links(handed: &Value) -> Vec<Value> {
    let parts = handed.get("exchange_parts").map_or(&[][..], list);
    parts
        .iter()
        .filter_map(|part| match text(&part["type"]) {
            "tool_call" => Some(json!([part["id"], part["name"], part["input"]])),
            "tool_result" => Some(json!([part["tool_call_id"], part["content"]])),
            _ => None,
        })
        .collect()
}

#[test]
fn a_repeated_step_replaces_its_result_in_place_and_errors_survive() {
    let dir = tempdir().unwrap();
    let check = |rows: &[Value], expected: Value| {
        let event = handed(&transcript(dir.path(), rows));
        assert_eq!(Value::Array(adapter_links(&event)), expected, "{rows:?}");
    };
    let both = |step| request(step, &["run_command", "read_file"]);
    let run = || {
        row(
            2,
            "GENERIC",
            json!({"status":"RUNNING","content":"started"}),
        )
    };
    let fail = |step| {
        row(
            step,
            "GENERIC",
            json!({"status":"ERROR","content":"","error":"no such file"}),
        )
    };
    let started = json!(["1/0", "started"]);
    let error = json!(["1/1", "no such file"]);
    let command = json!(["1/0", "run_command", {}]);
    let file = json!(["1/1", "read_file", {}]);
    for tail in [[back(2, "built"), fail(3)], [fail(3), back(2, "built")]] {
        let [a, b] = tail;
        check(
            &[ask(0), both(1), run(), a, b],
            json!([command, file, ["1/0", "built"], error]),
        );
    }
    check(
        &[ask(0), both(1), run(), back(3, "built"), fail(4)],
        json!([
            command,
            file,
            started,
            ["1/1", "built"],
            [null, "no such file"]
        ]),
    );
    check(
        &[
            ask(0),
            both(1),
            run(),
            fail(3),
            say(4, "waiting"),
            back(5, "built"),
        ],
        json!([command, file, started, error, [null, "built"]]),
    );
    check(
        &[ask(0), both(1), run(), fail(3)],
        json!([command, file, started, error]),
    );
    check(
        &[
            both(1),
            run(),
            fail(3),
            ask(4),
            request(5, &["read_file"]),
            back(2, "built"),
            fail(6),
        ],
        json!([["5/0", "read_file", {}], ["5/0", "no such file"]]),
    );

    let system = row(3, "SYSTEM_MESSAGE", json!({"content":"a word between"}));
    let rows = [
        ask(0),
        both(1),
        back(2, "pears"),
        system,
        back(4, "built"),
        request(5, &["list_dir"]),
        back(6, "listed"),
        back(7, "late"),
        both(8),
        back(9, "alone"),
    ];
    check(
        &rows,
        json!([
            command,
            file,
            [null, "pears"],
            [null, "built"],
            ["5/0", "list_dir", {}],
            ["5/0", "listed"],
            [null, "late"],
            ["8/0", "run_command", {}],
            ["8/1", "read_file", {}],
            [null, "alone"]
        ]),
    );
    let empty = plan(
        2,
        json!({"content":"first","thinking":"discarded","tool_calls":[]}),
    );
    let event = handed(&transcript(
        dir.path(),
        &[
            ask(0),
            row(1, "SYSTEM_MESSAGE", json!({"content":"discarded"})),
            empty,
            say(3, ANSWER),
        ],
    ));
    assert_eq!(event["said"], format!("first\n{ANSWER}"));
    assert!(event.get("exchange_parts").is_none(), "{event}");
}

fn calls_and_links(rows: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let dir = tempdir().unwrap();
    let path = transcript(dir.path(), rows);
    let adapter = adapter_links(&handed(&path));
    let log = fs::read_to_string(path).unwrap();
    let file = HistoryFile {
        stem: "agy".into(),
        parent: None,
    };
    let own = |id: &Value| {
        let id = id.as_str()?;
        Some(id.strip_prefix("agy:").unwrap_or(id).to_owned())
    };
    let messages = file.antigravity_messages(&log, 0).unwrap();

    let asked = messages
        .iter()
        .rposition(|message| message["type"] == "USER_INPUT" && message["source"] != "SYSTEM_SDK");
    let reader = messages[asked.map_or(0, |at| at + 1)..]
        .iter()
        .flat_map(|message| list(&message["parts"]))
        .filter_map(|part| match text(&part["kind"]) {
            "tool_call" => Some(json!([own(&part["id"]), part["name"], part["input"]])),
            "tool_result" => Some(json!([own(&part["id"]), part["output"]])),
            _ => None,
        })
        .collect();
    (adapter, reader)
}

fn agy_logs() -> impl Strategy<Value = Vec<Value>> {
    let kind = prop::sample::select(vec![
        ("USER_INPUT", "USER_EXPLICIT"),
        ("USER_INPUT", "SYSTEM_SDK"),
        ("SYSTEM_MESSAGE", "SYSTEM"),
        ("PLANNER_RESPONSE", "MODEL"),
        ("PLANNER_RESPONSE", "MODEL"),
        ("PLANNER_RESPONSE", "MODEL"),
        ("GENERIC", "MODEL"),
    ]);
    let block = (
        kind,
        0..5_usize,
        prop::bool::weighted(0.25),
        any::<bool>(),
        prop::bool::weighted(0.1),
    );
    prop::collection::vec(block, 1..12).prop_map(|blocks| {
        let (mut rows, mut step) = (Vec::new(), 0);
        for ((kind, source), calls, short, out_of_place, unindexed) in blocks {
            let calls = if kind == "PLANNER_RESPONSE" { calls } else { 0 };
            let mut held = json!({"source":source, "content":format!("step {step}")});
            if calls > 0 {
                held["tool_calls"] = (0..calls)
                    .map(|call| json!({"name":"look", "args":{"step":step, "call":call}}))
                    .collect();
            }
            let mut block = vec![row(step, kind, held)];
            for o in 1..=calls.saturating_sub(usize::from(short)) {
                let content = format!("step {}", step + o);
                block.push(back(step + o, &content));
            }
            if out_of_place {
                block[1..].reverse();
            }
            if unindexed {
                for each in &mut block {
                    each.as_object_mut().unwrap().remove("step_index");
                }
            }
            rows.extend(block);
            step += 1 + calls;
        }
        rows
    })
}

#[test]
fn one_agy_transcript_gives_the_same_calls_order_and_links_in_the_adapter_and_the_import_reader() {
    let calls = json!([
        {"name":"run_command","args":{"command":"make"}},
        {"name":"read_file","args":{"path":"pears.md"}}
    ]);
    let named = json!([
        {"id":"c:1","name":"inspect","args":{"page":4}},
        {"id":"c:2","name":"inspect","input":{"page":5}}
    ]);
    let running = |step, content| {
        row(
            step,
            "GENERIC",
            json!({"status":"RUNNING","content":content}),
        )
    };
    let (adapter, reader) = calls_and_links(&[
        ask(0),
        plan(1, json!({"content":"first","tool_calls":calls})),
        running(2, "started"),
        running(3, "opened"),
        back(4, "built"),
        back(3, RESULT),
        plan(5, json!({"tool_calls":named})),
        row(6, "GENERIC", json!({"tool_call_id":"c:2","content":"five"})),
        row(7, "GENERIC", json!({"tool_call_id":"c:1","content":"four"})),
        row(8, "TOOL_CALL", json!({"name":"look","args":{"at":"pears"}})),
        row(9, "TOOL_RESULT", json!({"content":"ripe"})),
        row(10, "CHECKPOINT", json!({"content":"kept"})),
        say(11, ANSWER),
    ]);
    let expected = json!([
        ["1/0","run_command",{"command":"make"}],["1/1","read_file",{"path":"pears.md"}],
        ["1/0","started"],["1/1",RESULT],[null,"built"],
        ["c:1","inspect",{"page":4}],["c:2","inspect",{"page":5}],
        ["c:2","five"],["c:1","four"],
        ["8/0","look",{"at":"pears"}],[null,"ripe"],[null,"kept"]
    ]);
    assert_eq!(adapter, list(&expected));
    assert_eq!(reader, list(&expected));
    let (adapter, reader) = calls_and_links(&[
        row(
            66,
            "USER_INPUT",
            json!({"source":"USER_EXPLICIT","content":PROMPT}),
        ),
        plan(67, json!({"tool_calls":calls})),
        back(69, "read"),
        back(68, "built"),
        say(70, ANSWER),
    ]);
    let expected = json!([
        ["67/0","run_command",{"command":"make"}],["67/1","read_file",{"path":"pears.md"}],
        ["67/1","read"],["67/0","built"]
    ]);
    assert_eq!(adapter, list(&expected));
    assert_eq!(reader, list(&expected));

    let mut runner = TestRunner::new(Config {
        cases: 64,
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(&agy_logs(), |rows| {
            let (adapter, reader) = calls_and_links(&rows);
            prop_assert_eq!(adapter, reader);
            Ok(())
        })
        .unwrap();
}

#[test]
fn the_full_transcript_supplies_typed_arguments_and_whole_text_only_when_current() {
    // agy's hook log keeps 2,048 characters on either side and stringifies each argument.
    fn cut(s: &str) -> String {
        format!("{}[cut by agy]{}", &s[..2048], &s[s.len() - 2048..])
    }
    let long = |word: &str| {
        (0..1000)
            .map(|n| format!("{word} {n}\n"))
            .collect::<String>()
    };
    let (said, came) = (long("said"), long("came back"));
    let rows = |said: &str, args: Value, came: &str| {
        [
            row(
                0,
                "USER_INPUT",
                json!({"source":"USER_EXPLICIT","content":PROMPT}),
            ),
            plan(
                1,
                json!({"content":said,"tool_calls":[{"name":"read_file","args":args}]}),
            ),
            back(2, came),
            say(3, ANSWER),
        ]
    };
    let typed = json!({"path":"pears.md","lines":[1,800],"whole":false});
    let strings = json!({"path":"pears.md","lines":"[1,800]","whole":"false"});
    let turn = seen(
        &rows(&cut(&said), strings, &cut(&came)),
        &rows(&said, typed.clone(), &came),
    );
    let parts = list(&turn["exchange"][1]["parts"]);
    let [first, call, result, last] = parts else {
        panic!("{parts:?}")
    };
    assert_eq!(first["kind"], "text");
    assert_eq!(first["payload"], said);
    assert_eq!(call["kind"], "tool_call");
    assert_eq!(
        serde_json::from_str::<Value>(text(&call["payload"])).unwrap(),
        typed
    );
    assert_eq!(result["kind"], "tool_result");
    assert_eq!(result["payload"], came);
    assert_eq!(last["payload"], ANSWER);
    assert!(words(&turn["turn"]).contains(&said));

    let dir = tempdir().unwrap();
    let read = |lines: Value| {
        plan(
            1,
            json!({"tool_calls":[{"name":"read_file","args":{"lines":lines}}]}),
        )
    };
    write_full(dir.path(), &[ask(0), read(json!([1, 800]))]);
    let named = transcript(
        dir.path(),
        &[ask(0), read(json!("[1,800]")), back(2, RESULT)],
    );
    let event = handed(&named);
    assert_eq!(
        event["exchange_parts"][0]["input"],
        json!({"lines":"[1,800]"})
    );
    assert_eq!(event["exchange_parts"][1]["content"], RESULT);
}

fn address_adapter() -> String {
    let address = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../kits/resident/address.py"
    );
    let read = "import runpy, sys; print(runpy.run_path(sys.argv[1])[sys.argv[2]], end='')";
    let out = Command::new("python3")
        .args(["-I", "-c", read, address, "ANTIGRAVITY_HOOK_ADAPTER"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn address_pys_start_hook_answers_inject_steps_as_attach_sh_does() {
    let address = address_adapter();

    let start = |adapter: &str, recall: &str| {
        let mut command = Command::new("python3");
        command.args(["-c", adapter, "start", "sh", "-c", recall]);
        let event = json!({"conversationId":"agy", "lastUserInput":PROMPT, "invocationNum":0});
        let out = fed(&mut command, event.to_string().as_bytes());
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let recalled = "cat > /dev/null; echo the vault recalls";
    let steps = json!({"injectSteps":[{"systemMessage":{"systemMessage":"the vault recalls\n"}}]});
    assert_eq!(start(&address, recalled), steps);
    for recall in [recalled, "cat > /dev/null"] {
        assert_eq!(start(&address, recall), start(agy_adapter(), recall));
    }
}

#[test]
fn exchange_parts() {
    let (kit, writer, next, room) = room();
    let latest = || kit.said_in(&room).pop().unwrap();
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

    let claude = json!([
        {"type":"user","message":{"content":"discarded"}},
        {"type":"assistant","message":{"content":"discarded"}},
        {"type":"user","message":{"content":[{"type":"text","text":PROMPT}]}},
        {"type":"assistant","message":{"content":[
            {"type":"thinking","thinking":"discarded"},
            {"type":"text","text":"first"},
            {"type":"tool_use","id":"c:1","name":"inspect","input":{"page":4},"extra":"discarded"}
        ]}},
        {"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"c:1","content":[{"type":"text","text":RESULT}]}
        ]}},
        {"type":"assistant","message":{"content":[
            {"type":"image","source":{"type":"base64","data":"discarded"}},
            {"type":"image_ref","ref":"page.png"},{"type":"text","text":ANSWER}
        ]}}
    ]);
    let path = transcript(kit.machine.folder(), list(&claude));
    let end = json!({"session_id":"claude","transcript_path":path,"person":"discarded"});
    assert!(hook(&kit, &writer, &room, own("end"), end).contains("kept turn "));
    let agy = json!([
        {"type":"PLANNER_RESPONSE","content":"discarded"},
        {"type":"USER_INPUT","content":PROMPT},
        {"type":"PLANNER_RESPONSE","content":"first"},
        {"type":"TOOL_CALL","id":"c:1","name":"inspect","input":{"page":4}},
        {"type":"TOOL_RESULT","tool_call_id":"c:1","content":RESULT},
        {"type":"IMAGE_REF","ref":"page.png"},
        {"type":"PLANNER_RESPONSE","content":ANSWER}
    ]);
    keep(&kit, &writer, &room, list(&agy));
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

    let posted = kit.by(
        &writer,
        "talk.turn.post",
        kit.post(&room, "asked: who?\ndone and said: me", json!([])),
    );
    assert!(read(&posted)["exchange"].is_null());
}
