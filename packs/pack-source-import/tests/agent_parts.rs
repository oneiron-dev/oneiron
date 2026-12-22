//! The session logs of Claude Code, Codex, Cursor and GitHub Copilot through
//! `HistoryFile::agent_messages` and through the import's source contract. Every log here is made
//! up: no agent runs and no sample of one is kept.

use pack_source_import::history::{
    AgentLogSource, DELEGATING_AGENT, HistoryConversation, HistoryFile, MAX_RECORD_BYTES,
    UNKNOWN_SPEAKER, decode_claude_code_log, decode_codex_rollout, decode_hook_transcript,
};
use pack_source_import::normalized::{IngestError, IngestSource};
use proptest::prelude::*;
use serde_json::{Value, json};

const HARNESSES: [&str; 4] = ["claude-code", "codex", "cursor", "copilot"];
const RECORDED_AT: u64 = 1_800_000_000_000;
/// The time every log here starts at, 2026-12-01T10:00:00Z.
const START: u64 = 1_796_119_200_000;

fn file(stem: &str) -> HistoryFile {
    HistoryFile {
        stem: stem.into(),
        parent: None,
    }
}

fn helper_file(stem: &str, parent: &str) -> HistoryFile {
    HistoryFile {
        stem: stem.into(),
        parent: Some(parent.into()),
    }
}

fn log(rows: &[Value]) -> String {
    rows.iter().map(|row| format!("{row}\n")).collect()
}

fn read(harness: &str, file: &HistoryFile, rows: &[Value]) -> Vec<Value> {
    file.agent_messages(harness, &log(rows), RECORDED_AT)
        .expect("the log reads")
}

fn column(messages: &[Value], name: &str) -> Vec<Value> {
    messages
        .iter()
        .map(|message| message[name].clone())
        .collect()
}

/// A second of the made-up session, as its log writes it.
fn at(second: usize) -> String {
    format!("2026-12-01T10:{:02}:{:02}Z", second / 60, second % 60)
}

fn with(mut row: Value, held: Value) -> Value {
    for (name, value) in held.as_object().expect("a row holds fields") {
        row[name] = value.clone();
    }
    row
}

/// A Claude Code row by its type, its uuid and what else it holds.
fn claude(kind: &str, uuid: &str, second: usize, held: Value) -> Value {
    with(
        json!({"type": kind, "uuid": uuid, "timestamp": at(second)}),
        held,
    )
}

fn claude_user(uuid: &str, second: usize, content: Value) -> Value {
    let message = json!({"role": "user", "content": content});
    claude("user", uuid, second, json!({"message": message}))
}

fn claude_reply(uuid: &str, second: usize, content: Value) -> Value {
    let message = json!({"role": "assistant", "model": "stand-in-model", "content": content});
    claude("assistant", uuid, second, json!({"message": message}))
}

fn queue(operation: &str, second: usize, held: Value) -> Value {
    let row = json!({"type": "queue-operation", "operation": operation, "timestamp": at(second)});
    with(row, held)
}

/// A Codex rollout's row.
fn codex(kind: &str, second: usize, payload: Value) -> Value {
    json!({"timestamp": at(second), "type": kind, "payload": payload})
}

fn item(second: usize, payload: Value) -> Value {
    codex("response_item", second, payload)
}

fn event(second: usize, payload: Value) -> Value {
    codex("event_msg", second, payload)
}

/// A Copilot event with its id.
fn copilot(kind: &str, id: &str, second: usize, data: Value) -> Value {
    json!({"type": kind, "id": id, "timestamp": at(second), "data": data})
}

/// The row's case, whole: a prompt, a reply that thinks, speaks and calls, and what the tool said.
#[test]
fn a_claude_code_turn_is_its_prompt_its_ordered_reply_and_the_complete_result() {
    let session = json!({"sessionId": "s-1", "cwd": "/work/fruit", "gitBranch": "main"});
    let input = json!({"path": "lists", "options": {"depth": 2, "skip": ["old", {"age": null}]}});
    let failure = "  no such folder: lists\n\n[exit 2]\n";
    let rows = [
        claude(
            "user",
            "u-1",
            1,
            json!({"parentUuid": null,
            "message": {"role": "user", "content": "Which fruit is on both lists?"}}),
        ),
        claude(
            "assistant",
            "a-1",
            2,
            json!({"parentUuid": "u-1", "requestId": "request-1",
            "message": {"id": "msg-1", "role": "assistant", "model": "stand-in-model", "content": [
                {"type": "thinking", "thinking": "Lists are files.", "signature": "c2lnbmVk"},
                {"type": "text", "text": "I will read both."},
                {"type": "tool_use", "id": "toolu-1", "name": "read_lists", "input": input}
            ], "usage": {"input_tokens": 12, "output_tokens": 34}}}),
        ),
        claude(
            "user",
            "u-2",
            3,
            json!({"parentUuid": "a-1", "toolUseResult": "Error: exit 2",
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu-1", "content": failure,
                    "is_error": true}
            ]}}),
        ),
    ]
    .map(|row| with(row, session.clone()));
    let envelope = |id: &str, role: &str, second: usize| {
        let own = json!({"messageId": id, "conversationId": "s-1", "platformSource": "claude-code",
            "role": role, "speakerId": null, "content": "",
            "occurredAt": START + 1000 * second as u64, "recordedAt": RECORDED_AT,
            "characterCard": null, "isGroupChat": false, "cwd": "/work/fruit", "branch": "main",
            "startedAt": START + 1000, "uuid": id, "timestamp": at(second)});
        with(own, session.clone())
    };
    assert_eq!(
        read("claude-code", &file("s-1"), &rows),
        [
            with(
                envelope("u-1", "user", 1),
                json!({"content": "Which fruit is on both lists?", "type": "user",
                    "parentUuid": null,
                    "parts": [{"kind": "text", "text": "Which fruit is on both lists?"}]})
            ),
            with(
                envelope("a-1", "assistant", 2),
                json!({"content": "I will read both.", "model": "stand-in-model",
                "type": "assistant", "parentUuid": "u-1", "parentId": "u-1",
                "requestId": "request-1",
                "message": {"id": "msg-1", "usage": {"input_tokens": 12, "output_tokens": 34}},
                "parts": [
                    {"kind": "reasoning", "text": "Lists are files.", "signature": "c2lnbmVk"},
                    {"kind": "text", "text": "I will read both."},
                    {"kind": "tool_call", "id": "toolu-1", "name": "read_lists", "input": input}
                ]})
            ),
            with(
                envelope("u-2", "user", 3),
                json!({"type": "user", "parentUuid": "a-1", "parentId": "a-1",
                    "toolUseResult": "Error: exit 2",
                    "parts": [{"kind": "tool_result", "id": "toolu-1", "output": failure,
                        "is_error": true}]})
            ),
        ]
    );
}

/// The contract over the same parse: every row is a message, and a record holds spoken words.
#[test]
fn the_source_contract_gives_every_row_as_a_message_and_only_spoken_words_as_records() {
    let rows = [
        claude_user("u-1", 1, json!("Which fruit?")),
        claude_reply("a-1", 2, json!([{"type": "thinking", "thinking": "Look."}])),
        claude_reply(
            "a-2",
            3,
            json!([{"type": "tool_use", "id": "t-1", "name": "look", "input": {}}]),
        ),
        claude_user(
            "u-2",
            4,
            json!([{"type": "tool_result", "tool_use_id": "t-1", "content": "pears"}]),
        ),
        claude(
            "system",
            "n-1",
            5,
            json!({"content": "The session is long."}),
        ),
        claude_reply("a-3", 6, json!([{"type": "text", "text": "Pears."}])),
    ];
    let log = log(&rows);
    let helper = helper_file("agent-x", "s-1");
    let source = AgentLogSource::new("claude-code", helper.clone()).unwrap();
    let import = source.parse_import(&log, RECORDED_AT).unwrap();
    let whole = helper
        .agent_messages("claude-code", &log, RECORDED_AT)
        .unwrap();
    assert_eq!(whole.len(), rows.len());
    for (message, whole) in import.messages.iter().zip(&whole) {
        for (name, value) in json!(message).as_object().unwrap() {
            assert_eq!(whole[name], *value, "{name} of {whole}");
        }
    }
    assert_eq!(import.messages.len(), rows.len());
    let records: Vec<_> = import
        .normalized
        .records
        .iter()
        .map(|record| {
            let at = record.occurred_at.map(|at| at - START);
            (
                record.source_record_id.as_str(),
                record.speaker.as_deref(),
                record.text.as_str(),
                at,
            )
        })
        .collect();
    assert_eq!(
        records,
        [
            ("u-1", Some(DELEGATING_AGENT), "Which fruit?", Some(1000)),
            ("n-1", Some("system"), "The session is long.", Some(5000)),
            ("a-3", Some("assistant"), "Pears.", Some(6000)),
        ]
    );
    assert_eq!(import.normalized.source_id, "claude-code");
    assert_eq!(source.normalize(&log), Ok(import.normalized));
}

/// Claude Code logs one reply as a row for each block, and one row may answer several calls.
#[test]
fn a_claude_code_reply_split_over_rows_keeps_each_block_under_its_own_uuid() {
    let picture = json!({"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="});
    let shown = json!([{"type": "text", "text": "a.png"}, {"type": "image", "source": picture}]);
    let messages = read(
        "claude-code",
        &file("s-1"),
        &[
            claude_user(
                "u-1",
                1,
                json!([
                    {"type": "image", "source": picture},
                    {"type": "text", "text": "What is this?"},
                    {"type": "document", "title": "notes", "source": {"type": "file", "file_id": "f-1"}}
                ]),
            ),
            claude_reply(
                "a-1",
                2,
                json!([{"type": "thinking", "thinking": "", "signature": "c2ln"}]),
            ),
            claude_reply(
                "a-2",
                3,
                json!([{"type": "redacted_thinking", "data": "b3BhcXVl"}]),
            ),
            claude_reply(
                "a-3",
                4,
                json!([{"type": "tool_use", "id": "t-1", "name": "look",
            "input": {"at": [1, [2, {"x": null}]]}}]),
            ),
            claude_reply(
                "a-4",
                5,
                json!([{"type": "server_tool_use", "id": "t-2", "name": "search",
            "input": {}}]),
            ),
            claude_user(
                "u-2",
                6,
                json!([
                    {"type": "tool_result", "tool_use_id": "t-2", "content": shown},
                    {"type": "tool_result", "tool_use_id": "t-1", "content": ""}
                ]),
            ),
            claude_reply(
                "a-5",
                7,
                json!([{"type": "text", "text": "A pear."}, "loose"]),
            ),
        ],
    );
    assert_eq!(
        column(&messages, "messageId"),
        ["u-1", "a-1", "a-2", "a-3", "a-4", "u-2", "a-5"]
    );
    assert_eq!(
        column(&messages, "content"),
        ["What is this?", "", "", "", "", "", "A pear."]
    );
    assert_eq!(
        column(&messages, "parts"),
        [
            json!([{"kind": "image", "source": picture},
                {"kind": "text", "text": "What is this?"},
                {"kind": "document", "type": "document", "title": "notes",
                    "source": {"type": "file", "file_id": "f-1"}}]),
            json!([{"kind": "reasoning", "text": "", "signature": "c2ln"}]),
            json!([{"kind": "reasoning", "text": "", "type": "redacted_thinking",
                "data": "b3BhcXVl"}]),
            json!([{"kind": "tool_call", "id": "t-1", "name": "look",
                "input": {"at": [1, [2, {"x": null}]]}}]),
            json!([{"kind": "tool_call", "id": "t-2", "name": "search", "input": {},
                "type": "server_tool_use"}]),
            json!([{"kind": "tool_result", "id": "t-2", "output": shown, "is_error": false},
                {"kind": "tool_result", "id": "t-1", "output": "", "is_error": false}]),
            json!([{"kind": "text", "text": "A pear."}, {"kind": "unknown", "value": "loose"}]),
        ]
    );
    assert_eq!(column(&messages, "speakerId"), vec![Value::Null; 7]);
}

/// A prompt typed while the agent was busy is said once, whichever of its rows the log has yet.
#[test]
fn a_queued_prompt_is_one_message_with_the_ids_of_all_its_rows() {
    let queued = [
        claude_user("u-1", 1, json!("Pears?")),
        queue(
            "enqueue",
            2,
            json!({"content": "And plums?", "sessionId": "s-1"}),
        ),
        queue("enqueue", 3, json!({"content": "And figs?"})),
        queue("remove", 4, json!({"content": "And plums?"})),
    ];
    let messages = read("claude-code", &file("s-1"), &queued);
    assert_eq!(column(&messages, "content"), ["Pears?", "And plums?"]);
    assert_eq!(messages[1]["messageId"], "s-1#L1");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["speakerId"], Value::Null);
    assert_eq!(messages[1]["occurredAt"], START + 2000);
    assert_eq!(messages[1]["operation"], "enqueue");
    assert_eq!(
        messages[1]["parts"],
        json!([{"kind": "text", "text": "And plums?"}])
    );

    let copy = claude(
        "attachment",
        "c-1",
        5,
        json!({"attachment": {"type": "queued_command",
        "prompt": "And plums?", "source_uuid": "q-1", "commandMode": "prompt"}}),
    );
    let later = [&queued[..], &[copy, queue("popAll", 6, json!({}))][..]].concat();
    let messages = read("claude-code", &file("s-1"), &later);
    assert_eq!(column(&messages, "messageId"), ["u-1", "q-1"]);
    assert_eq!(messages[1]["aliases"], json!(["s-1#L1", "c-1"]));
    assert_eq!(messages[1]["content"], "And plums?");
    assert_eq!(
        messages[1]["parts"],
        json!([{"kind": "text", "text": "And plums?"}])
    );
    assert_eq!(
        messages[1]["attachment"],
        json!({"type": "queued_command", "source_uuid": "q-1", "commandMode": "prompt"})
    );
}

/// A helper's words are its own thread's, the prompt it was given is the agent's that gave it, and
/// what the main log copies of them is only the link between the two.
#[test]
fn a_claude_code_helper_speaks_in_its_own_thread_and_its_call_stays_linked() {
    let aside = |row: Value| with(row, json!({"isSidechain": true, "agentId": "x"}));
    let prompt = claude_user("h-1", 3, json!("Look in b."));
    let answer = claude_reply("h-2", 4, json!([{"type": "text", "text": "Pears."}]));
    let progress = |uuid: &str, copy: &Value| {
        claude(
            "progress",
            uuid,
            4,
            json!({"parentToolUseID": "t-1", "data":
            {"type": "agent_progress", "agentId": "x", "prompt": "Look in b.", "message": copy}}),
        )
    };
    let ran = json!({"agentId": "x", "status": "completed", "totalTokens": 40});
    let call = json!([{"type": "tool_use", "id": "t-1", "name": "Task",
        "input": {"prompt": "Look in b."}}]);
    let result = json!([{"type": "tool_result", "tool_use_id": "t-1", "content": "Pears."}]);
    let messages = read(
        "claude-code",
        &file("s-1"),
        &[
            claude_user("u-1", 1, json!("Which fruit is in b?")),
            claude_reply("a-1", 2, call),
            progress("p-1", &prompt),
            aside(prompt.clone()),
            aside(answer.clone()),
            progress("p-2", &answer),
            with(claude_user("u-2", 5, result), json!({"toolUseResult": ran})),
        ],
    );
    assert_eq!(
        column(&messages, "messageId"),
        ["u-1", "a-1", "p-1", "h-1", "h-2", "u-2"]
    );
    let aside = "s-1/sidechain/x";
    assert_eq!(
        column(&messages, "conversationId"),
        ["s-1", "s-1", "s-1", aside, aside, "s-1"]
    );
    assert_eq!(
        column(&messages, "content"),
        ["Which fruit is in b?", "", "", "Look in b.", "Pears.", ""]
    );
    assert_eq!(messages[2]["role"], "system");
    assert_eq!(messages[2]["parentToolUseID"], "t-1");
    assert_eq!(
        messages[2]["data"],
        json!({"type": "agent_progress", "agentId": "x"})
    );
    assert_eq!(messages[2]["parts"], json!([]));
    assert_eq!(messages[3]["speakerId"], DELEGATING_AGENT);
    assert_eq!(messages[3]["parent"], "s-1");
    assert_eq!(messages[4]["speakerId"], Value::Null);
    assert_eq!(messages[5]["toolUseResult"], ran);

    // The same helper in a log of its own.
    let own = read(
        "claude-code",
        &helper_file("agent-x", "s-1"),
        &[
            with(prompt, json!({"isSidechain": true})),
            with(answer, json!({"isSidechain": true})),
        ],
    );
    assert_eq!(column(&own, "conversationId"), ["s-1/agent-x"; 2]);
    assert_eq!(column(&own, "parent"), ["s-1"; 2]);
    assert_eq!(
        column(&own, "speakerId"),
        [json!(DELEGATING_AGENT), Value::Null]
    );
}

/// Rows the host wrote are kept, and are neither the person's words nor a model's.
#[test]
fn what_the_host_wrote_is_kept_and_is_nobodys_speech() {
    let made_up = json!({"type": "assistant", "uuid": "e-1", "isApiErrorMessage": true,
        "message": {"role": "assistant", "model": "<synthetic>",
            "content": [{"type": "text", "text": "The service is busy."}]}});
    let command = "<command-name>/review</command-name><command-args>b.txt twice</command-args>";
    let messages = read(
        "claude-code",
        &file("s-1"),
        &[
            json!({"type": "summary", "summary": "Fruit", "leafUuid": "u-9"}),
            with(
                claude_user("m-1", 1, json!("Context.")),
                json!({"isMeta": true}),
            ),
            claude_user(
                "r-1",
                2,
                json!("<system-reminder>Be brief.</system-reminder>"),
            ),
            claude(
                "attachment",
                "f-1",
                3,
                json!({"attachment": {"type": "file", "name": "a.txt"}}),
            ),
            claude(
                "system",
                "n-1",
                4,
                json!({"subtype": "notice", "content": "Compacted."}),
            ),
            claude_user("u-1", 5, json!(command)),
            made_up,
            json!({"type": "mode", "mode": "plan"}),
        ],
    );
    assert_eq!(
        column(&messages, "messageId"),
        ["m-1", "r-1", "f-1", "n-1", "u-1", "e-1"]
    );
    assert_eq!(
        column(&messages, "role"),
        ["user", "user", "system", "system", "user", "assistant"]
    );
    assert_eq!(
        column(&messages, "content"),
        ["", "", "", "Compacted.", "/review b.txt twice", ""]
    );
    let nobody = json!(UNKNOWN_SPEAKER);
    let null = Value::Null;
    assert_eq!(
        column(&messages, "speakerId"),
        [&nobody, &nobody, &null, &null, &null, &null].map(Value::clone)
    );
    assert_eq!(
        messages[0]["parts"],
        json!([{"kind": "text", "text": "Context."}])
    );
    assert_eq!(
        messages[2]["attachment"],
        json!({"type": "file", "name": "a.txt"})
    );
    assert_eq!(messages[3]["subtype"], "notice");
    assert_eq!(
        messages[4]["parts"],
        json!([{"kind": "text", "text": command}])
    );
    assert_eq!(messages[5].get("model"), None);
    assert_eq!(messages[5]["message"], json!({"model": "<synthetic>"}));
    assert_eq!(messages[5]["occurredAt"], Value::Null);
}

/// A Codex turn, its events beside its items as the rollout logs them.
fn codex_turn() -> Vec<Value> {
    vec![
        codex(
            "session_meta",
            0,
            json!({"id": "t-1", "timestamp": at(0), "cwd": "/work/fruit",
            "git": {"branch": "main"}}),
        ),
        codex(
            "turn_context",
            1,
            json!({"model": "model-a", "cwd": "/work/fruit"}),
        ),
        item(
            2,
            json!({"type": "message", "role": "developer",
            "content": [{"type": "input_text", "text": "Be brief."}]}),
        ),
        item(
            3,
            json!({"type": "message", "role": "user", "id": "m-1",
            "content": [{"type": "input_text", "text": "Which fruit?"},
                {"type": "input_image", "image_url": "data:image/png;base64,iVBORw0KGgo="}]}),
        ),
        event(
            3,
            json!({"type": "user_message", "message": "Which fruit?",
            "images": ["data:image/png;base64,iVBORw0KGgo="]}),
        ),
        event(4, json!({"type": "agent_reasoning", "text": "Read a."})),
        item(
            5,
            json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": "Read a."}],
            "content": null, "encrypted_content": "c2VhbGVk"}),
        ),
        item(
            6,
            json!({"type": "function_call", "name": "shell", "call_id": "call-1",
            "arguments": "{\"command\": [\"cat\", \"a.txt\"], \"env\": {\"LANG\": null}}"}),
        ),
        event(
            7,
            json!({"type": "token_count", "info": {"last_token_usage": {"input_tokens": 9}}}),
        ),
        event(
            8,
            json!({"type": "exec_command_end", "call_id": "call-1", "exit_code": 3,
            "stderr": "no such file\n"}),
        ),
        item(
            8,
            json!({"type": "function_call_output", "call_id": "call-1",
            "output": " no such file\n"}),
        ),
        codex("turn_context", 9, json!({"model": "model-b"})),
        event(10, json!({"type": "agent_message", "message": "Pears."})),
        item(
            10,
            json!({"type": "message", "role": "assistant", "id": "m-2",
            "content": [{"type": "output_text", "text": "Pears."}]}),
        ),
    ]
}

/// What an event says of an item is on the item's message, and is no message again.
#[test]
fn a_codex_turn_keeps_its_items_in_order_and_each_event_with_its_item() {
    let messages = read("codex", &file("rollout-1"), &codex_turn());
    assert_eq!(
        column(&messages, "role"),
        [
            "developer",
            "user",
            "assistant",
            "assistant",
            "tool",
            "assistant"
        ]
    );
    assert_eq!(
        column(&messages, "content"),
        ["Be brief.", "Which fruit?", "", "", "", "Pears."]
    );
    assert_eq!(
        column(&messages, "parts"),
        [
            json!([{"kind": "text", "text": "Be brief."}]),
            json!([{"kind": "text", "text": "Which fruit?"},
                {"kind": "image", "image_url": "data:image/png;base64,iVBORw0KGgo="}]),
            json!([{"kind": "reasoning", "text": "Read a.", "type": "summary_text",
                "encrypted_content": "c2VhbGVk"}]),
            json!([{"kind": "tool_call", "id": "call-1", "name": "shell",
                "input": {"command": ["cat", "a.txt"], "env": {"LANG": null}}}]),
            json!([{"kind": "tool_result", "id": "call-1", "output": " no such file\n",
                "is_error": true}]),
            json!([{"kind": "text", "text": "Pears."}]),
        ]
    );
    let models: Vec<_> = messages
        .iter()
        .map(|message| message["model"].as_str())
        .collect();
    let (a, b) = (Some("model-a"), Some("model-b"));
    assert_eq!(models, [None, None, a, a, None, b]);
    assert_eq!(messages[1]["messageId"], "m-1");
    assert_eq!(messages[5]["messageId"], "m-2");
    assert_eq!(messages[3]["messageId"], "t-1/call-1");
    assert_eq!(messages[4]["messageId"], "t-1/call-1/output");
    assert_eq!(
        messages[3]["token_count"],
        json!({"last_token_usage": {"input_tokens": 9}})
    );
    assert_eq!(
        messages[4]["exec_command_end"],
        json!({"exit_code": 3, "stderr": "no such file\n"})
    );
    for (name, value) in [
        ("conversationId", "t-1"),
        ("cwd", "/work/fruit"),
        ("branch", "main"),
    ] {
        assert_eq!(column(&messages, name), [value; 6], "{name}");
    }
    assert_eq!(column(&messages, "startedAt"), [START; 6]);
    assert_eq!(messages[4]["occurredAt"], START + 8000);
}

/// A live rollout holds an event before its item: the message is the same one, by an id of it.
#[test]
fn a_codex_message_known_by_its_event_keeps_that_id_when_its_item_comes() {
    let turn = codex_turn();
    let whole = read("codex", &file("rollout-1"), &turn);
    let known = |rows: usize, at: usize, parts: Value| {
        let messages = read("codex", &file("rollout-1"), &turn[..rows]);
        assert_eq!(messages.len(), at + 1, "{messages:?}");
        assert_eq!(messages[at]["parts"], parts);
        assert_eq!(messages[at]["content"], whole[at]["content"]);
        let id = messages[at]["messageId"].clone();
        let aliases = whole[at]["aliases"].as_array().cloned().unwrap_or_default();
        assert!(
            whole[at]["messageId"] == id || aliases.contains(&id),
            "{id} of {}",
            whole[at]
        );
    };
    known(6, 2, json!([{"kind": "reasoning", "text": "Read a."}]));
    let ended = json!({"exit_code": 3, "stderr": "no such file\n"});
    known(
        10,
        4,
        json!([{"kind": "tool_result", "id": "call-1", "output": ended,
        "is_error": true}]),
    );
    known(13, 5, json!([{"kind": "text", "text": "Pears."}]));

    // Nothing but the result: it stands alone, and the log does not say that it went well.
    let alone = read(
        "codex",
        &file("rollout-1"),
        &[turn[0].clone(), turn[10].clone()],
    );
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0]["messageId"], "t-1/call-1/output");
    assert_eq!(alone[0]["role"], "tool");
    assert_eq!(
        alone[0]["parts"],
        json!([{"kind": "tool_result", "id": "call-1", "output": " no such file\n",
            "is_error": null}])
    );
}

/// The calls that are no functions, and what they gave back in their own ways.
#[test]
fn other_codex_calls_keep_their_input_and_what_they_say_of_their_end() {
    let output =
        json!([{"type": "input_text", "text": "a"}, {"type": "input_image", "image_url": "u"}]);
    let messages = read(
        "codex",
        &file("rollout-1"),
        &[
            item(
                1,
                json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "call-1",
            "status": "completed", "input": "*** Begin Patch\n{\"no\": json"}),
            ),
            event(
                2,
                json!({"type": "patch_apply_end", "call_id": "call-1", "success": true}),
            ),
            item(
                2,
                json!({"type": "custom_tool_call_output", "call_id": "call-1", "output": output}),
            ),
            item(
                3,
                json!({"type": "local_shell_call", "id": "ls-1", "call_id": null,
            "action": {"type": "exec", "command": ["ls"]}}),
            ),
            item(
                4,
                json!({"type": "web_search_call", "action": {"type": "search", "query": "pears"}}),
            ),
            event(
                5,
                json!({"type": "mcp_tool_call_end", "call_id": "call-2",
            "result": {"Ok": {"content": [{"type": "text", "text": "b"}], "isError": true}}}),
            ),
            item(
                6,
                json!({"type": "compaction_marker", "encrypted_content": "b3BhcXVl"}),
            ),
            item(
                7,
                json!({"type": "agent_message", "author": "/root/b", "recipient": "/root",
            "content": [{"type": "input_text", "text": "Done."}]}),
            ),
        ],
    );
    assert_eq!(
        column(&messages, "parts"),
        [
            json!([{"kind": "tool_call", "id": "call-1", "name": "apply_patch",
                "input": "*** Begin Patch\n{\"no\": json"}]),
            json!([{"kind": "tool_result", "id": "call-1", "output": output, "is_error": false}]),
            json!([{"kind": "tool_call", "id": "ls-1", "name": "local_shell_call",
                "input": {"type": "exec", "command": ["ls"]}}]),
            json!([{"kind": "tool_call", "id": null, "name": "web_search_call",
                "input": {"type": "search", "query": "pears"}}]),
            json!([{"kind": "tool_result", "id": "call-2", "is_error": true, "output":
                {"result": {"Ok": {"content": [{"type": "text", "text": "b"}], "isError": true}}}}]),
            json!([{"kind": "compaction_marker", "type": "compaction_marker",
                "encrypted_content": "b3BhcXVl"}]),
            json!([{"kind": "text", "text": "Done."}]),
        ]
    );
    assert_eq!(column(&messages, "content"), [""; 7]);
    assert_eq!(messages[0]["payload"]["status"], "completed");
    assert_eq!(messages[6]["speakerId"], "/root/b");
    let mut ids: Vec<String> = column(&messages, "messageId")
        .iter()
        .map(Value::to_string)
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 7);
}

/// A spawned thread's rollout begins with a copy of its parent's: the copy has the parent's ids,
/// and what the thread itself was asked is the delegating agent's.
#[test]
fn a_copied_codex_history_keeps_its_ids_and_a_spawned_threads_prompt_is_the_agents() {
    let parent = codex_turn();
    let meta = json!({"id": "t-2", "parent_thread_id": "t-1", "timestamp": at(20),
        "subagent_history_start_ordinal": parent.len() + 1});
    let ask = |text: &str| {
        json!({"type": "message", "role": "user",
        "content": [{"type": "input_text", "text": text}]})
    };
    let call =
        json!({"type": "function_call", "name": "look", "arguments": "{}", "call_id": "c-1"});
    let own = [item(21, ask("Look in b.")), item(22, call)];
    let rows = [
        &[codex("session_meta", 20, meta)][..],
        &parent[..],
        &own[..],
    ]
    .concat();
    let (copy, original) = (
        read("codex", &file("r-2"), &rows),
        read("codex", &file("r-1"), &parent),
    );
    assert_eq!(copy.len(), original.len() + 2);
    let copied = &copy[..original.len()];
    for name in [
        "messageId",
        "aliases",
        "parts",
        "content",
        "speakerId",
        "model",
    ] {
        assert_eq!(column(copied, name), column(&original, name), "{name}");
    }
    assert_eq!(column(&copy, "conversationId"), vec!["t-2"; copy.len()]);
    assert_eq!(column(&copy, "parent"), vec!["t-1"; copy.len()]);
    assert_eq!(copy[6]["content"], "Look in b.");
    assert_eq!(copy[6]["speakerId"], DELEGATING_AGENT);
    assert_eq!(copy[7]["messageId"], "t-2/c-1");
}

/// Cursor's rows have no ids and no times; their blocks are kept, and none of that is made up.
#[test]
fn cursor_rows_keep_their_blocks_and_say_what_is_missing() {
    let row = |role: &str, content: Value| json!({"role": role, "message": {"content": content}});
    let asked = "<timestamp>Tuesday</timestamp>\n<user_query>\nWhich fruit?\n</user_query>";
    let rows = [
        row("user", json!([{"type": "text", "text": asked}])),
        row(
            "assistant",
            json!([{"type": "tool_use", "name": "Read",
            "input": {"path": "a.txt", "lines": [1, [2]]}}]),
        ),
        row(
            "assistant",
            json!([{"type": "tool_use", "id": "t-2", "name": "Read", "input": {}}]),
        ),
        json!({"type": "turn_ended", "status": "completed"}),
        row(
            "user",
            json!([{"type": "tool_result", "tool_use_id": "t-2", "content": "pears"}]),
        ),
        row(
            "assistant",
            json!([{"type": "text", "text": "Pears."}, {"type": "sketch", "ref": 7}]),
        ),
        row("system", json!([{"type": "text", "text": "Be brief."}])),
    ];
    let messages = read("cursor", &file("c-1"), &rows);
    assert_eq!(
        column(&messages, "parts"),
        [
            json!([{"kind": "text", "text": asked}]),
            json!([{"kind": "tool_call", "id": null, "name": "Read",
                "input": {"path": "a.txt", "lines": [1, [2]]}}]),
            json!([{"kind": "tool_call", "id": "t-2", "name": "Read", "input": {}}]),
            json!([{"kind": "tool_result", "id": "t-2", "output": "pears", "is_error": null}]),
            json!([{"kind": "text", "text": "Pears."},
                {"kind": "sketch", "type": "sketch", "ref": 7}]),
            json!([{"kind": "text", "text": "Be brief."}]),
        ]
    );
    assert_eq!(
        column(&messages, "content"),
        ["Which fruit?", "", "", "", "Pears.", "Be brief."]
    );
    assert_eq!(column(&messages, "conversationId"), ["cursor:c-1"; 6]);
    assert_eq!(column(&messages, "occurredAt"), vec![Value::Null; 6]);
    let ids = column(&messages, "messageId");
    let asked = ids[0].as_str().unwrap();
    assert_eq!(ids[1], format!("{asked}/assistant"));
    assert_eq!(ids[2], format!("{asked}/assistant/2"));
    assert_eq!(ids[3], format!("{asked}/user"));

    let helper = read("cursor", &helper_file("c-2", "c-1"), &rows);
    assert_eq!(helper[0]["speakerId"], DELEGATING_AGENT);
    assert_eq!(helper[0]["parent"], "cursor:c-1");
    assert_eq!(helper[4]["speakerId"], Value::Null);
}

/// Copilot tells a call where it is asked for and again where it starts: it is one call.
#[test]
fn copilot_events_keep_each_call_once_with_what_it_gave_back() {
    let input = json!({"path": "a.txt", "range": [1, [2, 3]]});
    let error = json!({"message": "no such file", "code": "ENOENT"});
    let result = json!({"content": "pears", "detailedContent": "pears\n"});
    let picture = json!({"type": "blob", "mimeType": "image/png", "data": "iVBORw0KGgo="});
    let rows = [
        copilot(
            "session.start",
            "e-0",
            0,
            json!({"sessionId": "k-1", "startTime": at(0),
            "context": {"cwd": "/work/fruit", "branch": "main"}}),
        ),
        with(
            copilot(
                "user.message",
                "e-1",
                1,
                json!({"content": "Which fruit?", "attachments":
            [picture, {"type": "file", "path": "a.txt"}]}),
            ),
            json!({"parentId": "e-0"}),
        ),
        copilot("assistant.turn_start", "e-2", 2, json!({"turnId": "0"})),
        copilot(
            "assistant.message",
            "e-3",
            3,
            json!({"messageId": "m-1", "model": "model-a",
            "content": "", "reasoningText": "Read a.", "reasoningOpaque": "b3BhcXVl",
            "toolRequests": [{"toolCallId": "call-1", "name": "view", "type": "function",
                "arguments": input}], "outputTokens": 7}),
        ),
        copilot(
            "tool.execution_start",
            "e-4",
            4,
            json!({"toolCallId": "call-1", "toolName": "view",
            "arguments": input}),
        ),
        copilot(
            "tool.execution_complete",
            "e-5",
            5,
            json!({"toolCallId": "call-1",
            "success": false, "error": error}),
        ),
        copilot(
            "tool.execution_start",
            "e-6",
            6,
            json!({"toolCallId": "call-2", "toolName": "list",
            "arguments": {}}),
        ),
        copilot(
            "tool.execution_complete",
            "e-7",
            7,
            json!({"toolCallId": "call-2",
            "success": true, "result": result}),
        ),
        copilot(
            "system.notification",
            "e-8",
            8,
            json!({"content": "A shell ended."}),
        ),
        copilot(
            "assistant.message",
            "e-9",
            9,
            json!({"content": "Pears.", "toolRequests": []}),
        ),
    ];
    let messages = read("copilot", &file("folder"), &rows);
    assert_eq!(
        column(&messages, "messageId"),
        ["e-1", "e-3", "e-5", "e-6", "e-7", "e-8", "e-9"].map(|id| format!("copilot:{id}"))
    );
    assert_eq!(
        column(&messages, "role"),
        [
            "user",
            "assistant",
            "tool",
            "assistant",
            "tool",
            "system",
            "assistant"
        ]
    );
    assert_eq!(
        column(&messages, "content"),
        ["Which fruit?", "", "", "", "", "A shell ended.", "Pears."]
    );
    assert_eq!(
        column(&messages, "parts"),
        [
            json!([{"kind": "text", "text": "Which fruit?"},
                {"kind": "image", "type": "blob", "mimeType": "image/png", "data": "iVBORw0KGgo="},
                {"kind": "file", "type": "file", "path": "a.txt"}]),
            json!([{"kind": "reasoning", "text": "Read a.", "data": "b3BhcXVl"},
                {"kind": "tool_call", "id": "call-1", "name": "view", "input": input}]),
            json!([{"kind": "tool_result", "id": "call-1", "output": error, "is_error": true}]),
            json!([{"kind": "tool_call", "id": "call-2", "name": "list", "input": {}}]),
            json!([{"kind": "tool_result", "id": "call-2", "output": result, "is_error": false}]),
            json!([{"kind": "text", "text": "A shell ended."}]),
            json!([{"kind": "text", "text": "Pears."}]),
        ]
    );
    for (name, value) in [("cwd", "/work/fruit"), ("branch", "main")] {
        assert_eq!(column(&messages, name), [value; 7], "{name}");
    }
    assert_eq!(column(&messages, "conversationId"), ["copilot:k-1"; 7]);
    assert_eq!(messages[0]["parentId"], "copilot:e-0");
    assert_eq!(messages[1]["model"], "model-a");
    assert_eq!(
        messages[1]["data"],
        json!({"messageId": "m-1", "outputTokens": 7})
    );
}

/// Who speaks on Copilot's user side: the person, an agent, or the harness itself.
#[test]
fn copilot_prompts_are_whose_the_log_says() {
    let aside = |row: Value| with(row, json!({"agentId": "h-1"}));
    let messages = read(
        "copilot",
        &file("k-1"),
        &[
            copilot("user.message", "e-1", 1, json!({"content": "Which fruit?"})),
            copilot(
                "user.message",
                "e-2",
                2,
                json!({"content": "Steps.", "source": "skill-fruit"}),
            ),
            copilot(
                "user.message",
                "e-3",
                3,
                json!({"content": "Look.", "source": "agent-1"}),
            ),
            copilot(
                "subagent.started",
                "e-4",
                4,
                json!({"toolCallId": "call-1", "agentName": "b"}),
            ),
            aside(copilot(
                "user.message",
                "e-5",
                5,
                json!({"content": "Look in b."}),
            )),
            aside(copilot(
                "assistant.message",
                "e-6",
                6,
                json!({"content": "Pears."}),
            )),
        ],
    );
    assert_eq!(
        column(&messages, "content"),
        ["Which fruit?", "", "Look.", "", "Look in b.", "Pears."]
    );
    let (null, agent) = (Value::Null, json!(DELEGATING_AGENT));
    assert_eq!(
        column(&messages, "speakerId"),
        [&null, &json!(UNKNOWN_SPEAKER), &agent, &null, &agent, &null].map(Value::clone)
    );
    let (main, helper) = ("copilot:k-1", "copilot:k-1/agent/h-1");
    assert_eq!(
        column(&messages, "conversationId"),
        [main, main, main, main, helper, helper]
    );
    assert_eq!(
        messages[1]["parts"],
        json!([{"kind": "text", "text": "Steps."}])
    );
    assert_eq!(
        messages[3]["data"],
        json!({"toolCallId": "call-1", "agentName": "b"})
    );
    assert_eq!(messages[4]["parent"], main);
}

/// Parsing keeps what arguments say; where it would not, the spelling the log has stays beside it.
#[test]
fn arguments_that_parsing_would_change_keep_their_spelling() {
    let part = |harness: &str, row: &str| {
        let log = format!("{row}\n");
        let messages = file("s-1")
            .agent_messages(harness, &log, RECORDED_AT)
            .unwrap();
        messages[0]["parts"][0].clone()
    };
    let long = r#"{"id": 123456789012345678901234567890, "note": "a \u00e9"}"#;
    let twice = r#"{"path": "a", "path": "b"}"#;
    let plain = r#"{ "path" : "\u00e9/\n", "n": [1, 2.50e1, -0.0], "big": 18446744073709551615 }"#;
    let broken = r#"{"path": "a.t"#;
    let codex = |arguments: &str| {
        let call = json!({"type": "function_call", "name": "look", "arguments": arguments});
        part("codex", &item(1, call).to_string())
    };
    let claude = |input: &str| {
        let block =
            format!(r#"{{"type": "tool_use", "id": "t-1", "name": "look", "input": {input}}}"#);
        let message = format!(r#"{{"role": "assistant", "content": [{block}]}}"#);
        part(
            "claude-code",
            &format!(r#"{{"type": "assistant", "message": {message}}}"#),
        )
    };
    for spelled in [long, twice] {
        for call in [codex(spelled), claude(spelled)] {
            assert_eq!(call["arguments"], spelled, "{call}");
            assert!(call["input"].is_object(), "{call}");
        }
    }
    for call in [codex(plain), claude(plain)] {
        assert_eq!(call["input"]["path"], "é/\n");
        assert_eq!(call["input"]["big"], u64::MAX);
    }
    assert_eq!(codex(broken)["input"], broken);
    assert_eq!(codex(broken).get("arguments"), None);
    assert_eq!(codex(r#"{"a": "1, \"b\": 2"}"#).get("arguments"), None);
}

/// A live log ends in a line that is half-written: what is before it is read, and it is read when
/// it is whole. A text that is no such log is refused.
#[test]
fn a_half_written_last_line_waits_and_another_text_is_refused() {
    for harness in HARNESSES {
        let source = file("s-1");
        let read = |text: &str| source.agent_messages(harness, text, RECORDED_AT);
        let whole = log(&told(
            harness,
            &[Turn::Asks("pears", true), Turn::Replies("figs", true)],
        ));
        let last = whole.trim_end().rfind('\n').unwrap() + 1;
        let half = &whole[..last + (whole.len() - last) / 2];
        assert_eq!(read(half), read(&whole[..last]), "{harness}");
        assert_eq!(
            column(&read(&whole).unwrap(), "content"),
            ["pears", "figs"],
            "{harness}"
        );
        for nothing in ["", "\n \n", r#"{"type": "use"#] {
            assert_eq!(read(nothing), Ok(Vec::new()), "{harness}");
        }
        for other in [
            "pears\nplums\n",
            "[1, 2]\n",
            "{\"type\": \"user\"}}\n{\"a\": ",
        ] {
            let refused = read(other);
            assert!(
                matches!(&refused, Err(IngestError::UnsupportedSchema { source_id, .. }) if *source_id == harness),
                "{harness}: {refused:?}"
            );
        }
    }
    let unknown = file("s-1").agent_messages("antigravity", "", RECORDED_AT);
    assert!(
        matches!(&unknown, Err(IngestError::UnsupportedSchema { found, .. }) if found == "antigravity")
    );
    assert_eq!(
        AgentLogSource::new("antigravity", file("s-1")).err(),
        unknown.err()
    );
}

/// One thing that happens in a session.
#[derive(Debug, Clone, Copy)]
enum Turn {
    /// The person's words, and whether the log gives them an id (for Claude Code: whether they
    /// did not wait in its queue).
    Asks(&'static str, bool),
    Replies(&'static str, bool),
    Thinks(&'static str),
    /// A call, and whether it went well.
    Calls(bool),
    /// The harness's own words, which Cursor does not log.
    Notes(&'static str),
}

fn turns() -> impl Strategy<Value = Vec<Turn>> {
    let words = || prop::sample::select(vec!["pears", "plums", "pears and plums"]);
    let turn = prop_oneof![
        (words(), any::<bool>()).prop_map(|(words, id)| Turn::Asks(words, id)),
        (words(), any::<bool>()).prop_map(|(words, id)| Turn::Replies(words, id)),
        words().prop_map(Turn::Thinks),
        any::<bool>().prop_map(Turn::Calls),
        words().prop_map(Turn::Notes),
    ];
    prop::collection::vec(turn, 0..12)
}

/// The same session as each harness logs it, its second telling of a thing included.
fn told(harness: &str, turns: &[Turn]) -> Vec<Value> {
    let mut rows = match harness {
        "codex" => vec![
            codex("session_meta", 0, json!({"id": "t-1", "timestamp": at(0)})),
            codex("turn_context", 0, json!({"model": "stand-in-model"})),
        ],
        "copilot" => vec![copilot(
            "session.start",
            "start",
            0,
            json!({"sessionId": "k-1"}),
        )],
        _ => Vec::new(),
    };
    for (n, turn) in turns.iter().enumerate() {
        let (id, call) = (format!("id-{n}"), format!("call-{n}"));
        rows.extend(match harness {
            "claude-code" => told_by_claude_code(turn, n, &id, &call),
            "codex" => told_by_codex(turn, n, &id, &call),
            "cursor" => told_by_cursor(turn, &call),
            _ => told_by_copilot(turn, n, &id, &call),
        });
    }
    rows
}

fn told_by_claude_code(turn: &Turn, n: usize, id: &str, call: &str) -> Vec<Value> {
    match *turn {
        Turn::Asks(words, true) => vec![claude_user(id, n, json!(words))],
        Turn::Asks(words, false) => vec![
            queue("enqueue", n, json!({"content": words})),
            queue("dequeue", n, json!({})),
            claude_user(id, n, json!([{"type": "text", "text": words}])),
        ],
        Turn::Replies(words, stated) => {
            let mut row = claude_reply(id, n, json!([{"type": "text", "text": words}]));
            if !stated {
                row.as_object_mut().unwrap().remove("uuid");
            }
            vec![row]
        }
        Turn::Thinks(words) => {
            vec![claude_reply(
                id,
                n,
                json!([{"type": "thinking", "thinking": words}]),
            )]
        }
        Turn::Calls(went_well) => vec![
            claude_reply(
                id,
                n,
                json!([{"type": "tool_use", "id": call, "name": "look",
                "input": {"for": "pears"}}]),
            ),
            claude_user(
                &format!("{id}-result"),
                n,
                json!([{"type": "tool_result",
                "tool_use_id": call, "content": "plums", "is_error": !went_well}]),
            ),
        ],
        Turn::Notes(words) => vec![claude("system", id, n, json!({"content": words}))],
    }
}

fn told_by_codex(turn: &Turn, n: usize, id: &str, call: &str) -> Vec<Value> {
    let message = |role: &str, kind: &str, words: &str, stated: bool| {
        let id = stated.then_some(id);
        item(
            n,
            json!({"type": "message", "role": role, "id": id,
            "content": [{"type": kind, "text": words}]}),
        )
    };
    match *turn {
        Turn::Asks(words, stated) => vec![
            message("user", "input_text", words, stated),
            event(n, json!({"type": "user_message", "message": words})),
        ],
        Turn::Replies(words, stated) => vec![
            event(n, json!({"type": "agent_message", "message": words})),
            message("assistant", "output_text", words, stated),
        ],
        Turn::Thinks(words) => vec![
            event(n, json!({"type": "agent_reasoning", "text": words})),
            item(
                n,
                json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": words}]}),
            ),
        ],
        Turn::Calls(went_well) => vec![
            item(
                n,
                json!({"type": "function_call", "name": "look", "call_id": call,
                "arguments": "{\"for\": \"pears\"}"}),
            ),
            event(n, json!({"type": "token_count", "info": {"total": n}})),
            event(
                n,
                json!({"type": "exec_command_end", "call_id": call,
                "exit_code": u8::from(!went_well)}),
            ),
            item(
                n,
                json!({"type": "function_call_output", "call_id": call, "output": "plums"}),
            ),
        ],
        Turn::Notes(words) => vec![message("developer", "input_text", words, false)],
    }
}

fn told_by_cursor(turn: &Turn, call: &str) -> Vec<Value> {
    let row = |role: &str, block: Value| json!({"role": role, "message": {"content": [block]}});
    match *turn {
        Turn::Asks(words, _) => {
            let words = format!("<user_query>{words}</user_query>");
            vec![row("user", json!({"type": "text", "text": words}))]
        }
        Turn::Replies(words, _) => vec![row("assistant", json!({"type": "text", "text": words}))],
        Turn::Thinks(words) => {
            vec![row(
                "assistant",
                json!({"type": "thinking", "thinking": words}),
            )]
        }
        Turn::Calls(went_well) => vec![
            row(
                "assistant",
                json!({"type": "tool_use", "id": call, "name": "look",
                "input": {"for": "pears"}}),
            ),
            row(
                "user",
                json!({"type": "tool_result", "tool_use_id": call, "content": "plums",
                "is_error": !went_well}),
            ),
        ],
        Turn::Notes(_) => vec![json!({"type": "turn_ended"})],
    }
}

fn told_by_copilot(turn: &Turn, n: usize, id: &str, call: &str) -> Vec<Value> {
    match *turn {
        Turn::Asks(words, _) => vec![copilot("user.message", id, n, json!({"content": words}))],
        Turn::Replies(words, _) => {
            vec![copilot(
                "assistant.message",
                id,
                n,
                json!({"content": words}),
            )]
        }
        Turn::Thinks(words) => vec![copilot(
            "assistant.message",
            id,
            n,
            json!({"content": "", "reasoningText": words}),
        )],
        Turn::Calls(went_well) => vec![
            copilot(
                "assistant.message",
                id,
                n,
                json!({"content": "", "toolRequests":
                [{"toolCallId": call, "name": "look", "arguments": {"for": "pears"}}]}),
            ),
            copilot(
                "tool.execution_start",
                &format!("{id}-start"),
                n,
                json!({"toolCallId": call,
                "toolName": "look", "arguments": {"for": "pears"}}),
            ),
            copilot(
                "tool.execution_complete",
                &format!("{id}-end"),
                n,
                json!({"toolCallId": call,
                "success": went_well, "result": "plums"}),
            ),
        ],
        Turn::Notes(words) => vec![copilot(
            "system.notification",
            id,
            n,
            json!({"content": words}),
        )],
    }
}

/// What happened, as the parts of a whole log's messages say it.
fn story(harness: &str, turns: &[Turn]) -> Vec<Value> {
    let part = |n: usize, turn: &Turn| match *turn {
        Turn::Asks(words, _) => json!([["user", words, "text", words]]),
        Turn::Replies(words, _) => json!([["assistant", words, "text", words]]),
        Turn::Thinks(words) => json!([["assistant", "", "reasoning", words]]),
        Turn::Calls(went_well) => {
            let call = format!("call-{n}");
            let input = json!({"for": "pears"});
            let end = json!(["", "tool_result", call, "plums", !went_well]);
            json!([["assistant", "", "tool_call", call, input], end])
        }
        Turn::Notes(_) if harness == "cursor" => json!([]),
        Turn::Notes(words) => json!([["system", words, "text", words]]),
    };
    let parts = turns.iter().enumerate().map(|(n, turn)| part(n, turn));
    parts
        .flat_map(|parts| parts.as_array().cloned().unwrap())
        .collect()
}

/// A message in the words of [`story`].
fn retold(message: &Value) -> Value {
    let parts = message["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1, "{message}");
    let (role, said, part) = (
        message["role"].as_str().unwrap(),
        &message["content"],
        &parts[0],
    );
    let role = if role == "developer" { "system" } else { role };
    let words = part["text"].as_str().unwrap_or_default();
    let words = words
        .trim_start_matches("<user_query>")
        .trim_end_matches("</user_query>");
    match part["kind"].as_str().unwrap() {
        "tool_call" => json!([role, said, "tool_call", part["id"], part["input"]]),
        "tool_result" => json!([
            said,
            "tool_result",
            part["id"],
            part["output"],
            part["is_error"]
        ]),
        kind => json!([role, said, kind, words]),
    }
}

/// The words a person or the assistant said, as the harness's text reader gives them.
fn spoken(harness: &str, text: &str) -> Vec<HistoryConversation> {
    let file = file("s-1");
    match harness {
        "claude-code" => decode_claude_code_log(text, &file, MAX_RECORD_BYTES),
        "codex" => decode_codex_rollout(text, &file, MAX_RECORD_BYTES),
        _ => decode_hook_transcript(text, &file, MAX_RECORD_BYTES).unwrap(),
    }
}

proptest! {
    /// Whatever happens in a session, in whatever order, each harness's log gives it back: every
    /// thing once and in order, the spoken words of the text readers and nothing else in
    /// `content`, and a log read while it is written gives messages that stand when it goes on.
    #[test]
    fn a_session_reads_the_same_from_every_harness_and_what_was_read_stands(
        turns in turns(),
        cut in 0..=100_usize,
    ) {
        for harness in HARNESSES {
            let text = log(&told(harness, &turns));
            let read = |text: &str| {
                file("s-1").agent_messages(harness, text, RECORDED_AT).expect("the log reads")
            };
            let messages = read(&text);
            let retold: Vec<Value> = messages.iter().map(retold).collect();
            prop_assert_eq!(retold, story(harness, &turns), "{}", harness);

            let mut said = messages.iter().filter(|message| {
                message["content"] != "" && matches!(message["role"].as_str(), Some("user" | "assistant"))
            });
            let conversations = spoken(harness, &text);
            for word in conversations.iter().flat_map(|conversation| &conversation.messages) {
                let message = said.next().expect("the text readers' words are on a message");
                prop_assert_eq!(&message["messageId"], &word.native_id);
                prop_assert_eq!(&message["content"], &word.text);
                prop_assert_eq!(&message["speakerId"], &json!(word.said_by));
                prop_assert_eq!(&message["occurredAt"], &json!(word.at_ms));
                prop_assert_eq!(message["model"].as_str(), word.model.as_deref());
                let alias = message["aliases"].as_array().and_then(|aliases| aliases[0].as_str());
                prop_assert_eq!(alias, word.alias.as_deref());
            }
            prop_assert_eq!(said.next(), None);

            for early in read(&text[..text.len() * cut / 100]) {
                let id = &early["messageId"];
                let known = messages.iter().filter(|message| {
                    let aliases = message["aliases"].as_array();
                    message["messageId"] == *id || aliases.is_some_and(|aliases| aliases.contains(id))
                });
                let known: Vec<&Value> = known.collect();
                prop_assert_eq!(known.len(), 1, "{}: {} in {:?}", harness, id, messages);
                for name in ["conversationId", "role", "content", "speakerId", "recordedAt"] {
                    prop_assert_eq!(&known[0][name], &early[name], "{} of {}", name, id);
                }
            }
        }
    }
}
