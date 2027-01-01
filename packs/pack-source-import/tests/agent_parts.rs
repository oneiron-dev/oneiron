//! The session logs of Claude Code, Codex, Cursor and GitHub Copilot through
//! `HistoryFile::agent_messages` and through the import's source contract. Every log here is made
//! up: no agent runs and no sample of one is kept.

use pack_source_import::history::{
    DELEGATING_AGENT, HistoryConversation, HistoryFile, MAX_RECORD_BYTES, decode_claude_code_log,
    decode_codex_rollout, decode_hook_transcript,
};
use proptest::prelude::*;
use serde_json::{Value, json};

#[path = "agent_parts/antigravity.rs"]
mod antigravity;

const RECORDED_AT: u64 = 1_800_000_000_000;
const START: u64 = 1_796_119_200_000;

fn file(stem: &str) -> HistoryFile {
    HistoryFile {
        stem: stem.into(),
        parent: None,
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

fn at(second: usize) -> String {
    format!("2026-12-01T10:{:02}:{:02}Z", second / 60, second % 60)
}

fn with(mut row: Value, held: Value) -> Value {
    row.as_object_mut()
        .unwrap()
        .extend(held.as_object().unwrap().clone());
    row
}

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

fn codex(kind: &str, second: usize, payload: Value) -> Value {
    json!({"timestamp": at(second), "type": kind, "payload": payload})
}

fn item(second: usize, payload: Value) -> Value {
    codex("response_item", second, payload)
}

fn event(second: usize, payload: Value) -> Value {
    codex("event_msg", second, payload)
}

fn copilot(kind: &str, id: &str, second: usize, data: Value) -> Value {
    json!({"type": kind, "id": id, "timestamp": at(second), "data": data})
}

#[test]
fn an_unflagged_result_went_well_only_in_claude_code_and_only_when_a_client_ran_the_tool() {
    let unavailable = json!({"type": "web_search_tool_result_error", "error_code": "unavailable"});
    let overloaded = json!({"type": "advisor_tool_result_error", "error_code": "overloaded"});
    let found = json!([{"type": "web_search_result", "title": "Pears",
        "url": "https://fruit.example/pears", "encrypted_content": "b3BhcXVl", "page_age": null}]);
    let advice = json!({"type": "advisor_result", "text": "Look in b."});
    let client = json!([{"type": "tool_result", "tool_use_id": "t-5", "content": "pears"}]);
    let messages = read(
        "claude-code",
        &file("s-1"),
        &[
            claude_reply(
                "a-1",
                1,
                json!([
                    {"type": "web_search_tool_result", "tool_use_id": "t", "content": unavailable},
                    {"type": "web_search_tool_result", "tool_use_id": "t-2", "content": found},
                    {"type": "advisor_tool_result", "tool_use_id": "t-3", "content": [overloaded]},
                    {"type": "advisor_tool_result", "tool_use_id": "t-4", "content": advice}
                ]),
            ),
            claude_user("u-1", 2, client.clone()),
        ],
    );
    assert_eq!(
        column(&messages, "parts"),
        [
            json!([
                {"kind": "tool_result", "type": "web_search_tool_result", "id": "t",
                    "output": unavailable, "is_error": true},
                {"kind": "tool_result", "type": "web_search_tool_result", "id": "t-2",
                    "output": found, "is_error": null},
                {"kind": "tool_result", "type": "advisor_tool_result", "id": "t-3",
                    "output": [overloaded], "is_error": true},
                {"kind": "tool_result", "type": "advisor_tool_result", "id": "t-4",
                    "output": advice, "is_error": null}
            ]),
            json!([{"kind": "tool_result", "id": "t-5", "output": "pears", "is_error": false}]),
        ]
    );
    let row = json!({"role": "user", "message": {"content": client}});
    assert_eq!(
        column(&read("cursor", &file("c-1"), &[row]), "parts"),
        [json!([{"kind": "tool_result", "id": "t-5", "output": "pears", "is_error": null}])]
    );
}

proptest! {
    #[test]
    fn any_server_result_is_a_success_only_where_its_flag_says_so(
        tool in "[a-z]{1,9}(_[a-z]{1,9}){0,2}",
        failed in any::<bool>(),
        listed in any::<bool>(),
        flag in any::<Option<bool>>(),
    ) {
        let kind = format!("{tool}_tool_result");
        let end = if failed { format!("{kind}_error") } else { format!("{tool}_result") };
        let mut content = json!({"type": end, "error_code": "unavailable"});
        if listed {
            content = json!([{"type": "text", "text": "pears"}, content]);
        }
        let mut block = json!({"type": kind, "tool_use_id": "t-1", "content": content});
        if let Some(flag) = flag {
            block["is_error"] = json!(flag);
        }
        let messages = read("claude-code", &file("s-1"), &[claude_reply("a-1", 1, json!([block]))]);
        let is_error = flag.or(failed.then_some(true));
        prop_assert_eq!(
            &messages[0]["parts"],
            &json!([{"kind": "tool_result", "type": kind, "id": "t-1", "output": content,
                "is_error": is_error}])
        );
    }
}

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

#[test]
fn codex_reasoning_echo_sweep_does_not_stop_at_previously_cleared_event() {
    let thought = |text: &str| json!({"type": "reasoning", "summary": [{"text": text}]});
    let rows = [
        item(1, thought("First")),
        event(2, json!({"type": "agent_reasoning", "text": "Second"})),
        event(3, json!({"type": "agent_reasoning", "text": "First"})),
        item(4, thought("Second")),
    ];
    let messages = read("codex", &file("rollout"), &rows);
    let thoughts: Vec<_> = messages
        .iter()
        .map(|message| message["parts"][0]["text"].as_str().expect("thought"))
        .collect();
    assert_eq!(thoughts, ["First", "Second"]);
}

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

#[derive(Debug, Clone, Copy)]
enum Turn {
    Asks(&'static str, bool),
    Replies(&'static str, bool),
    Thinks(&'static str),
    Calls(bool),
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

fn request(id: &str, n: usize, text: &str, call: &str, name: &str, args: Value) -> [Value; 2] {
    let request = json!({"toolCallId":call, "name":name, "arguments":args});
    let message = json!({"content":text, "toolRequests":[request]});
    let start = json!({"toolCallId":call, "toolName":name, "arguments":args});
    [
        copilot("assistant.message", id, n, message),
        copilot("tool.execution_start", &format!("{id}-start"), n, start),
    ]
}

fn recordings(turns: &[Turn]) -> [(&'static str, Vec<Value>); 4] {
    let mut claude_code = vec![];
    let mut cursor = vec![];
    let mut rollout = vec![
        codex("session_meta", 0, json!({"id":"t-1","timestamp":at(0)})),
        codex("turn_context", 0, json!({"model":"stand-in-model"})),
    ];
    let mut events = vec![copilot(
        "session.start",
        "start",
        0,
        json!({"sessionId":"k-1"}),
    )];
    let cursor_row = |role: &str, block: &Value| json!({"role":role,"message":{"content":[block]}});
    for (n, &turn) in turns.iter().enumerate() {
        let id = format!("id-{n}");
        let message = |role: &str, kind: &str, words: &str, stated: bool| {
            let block = json!({"type":kind,"text":words});
            item(
                n,
                json!({"type":"message","role":role,"id":stated.then_some(&id),"content":[block]}),
            )
        };
        match turn {
            Turn::Asks(words, stated) => {
                if stated {
                    claude_code.push(claude_user(&id, n, json!(words)));
                } else {
                    claude_code.push(queue("enqueue", n, json!({"content":words})));
                    claude_code.push(queue("dequeue", n, json!({})));
                    let blocks = json!([{"type":"text","text":words}]);
                    claude_code.push(claude_user(&id, n, blocks));
                }
                let query = format!("<user_query>{words}</user_query>");
                cursor.push(cursor_row("user", &json!({"type":"text","text":query})));
                rollout.push(message("user", "input_text", words, stated));
                rollout.push(event(n, json!({"type":"user_message","message":words})));
                events.push(copilot("user.message", &id, n, json!({"content":words})));
            }
            Turn::Replies(words, stated) => {
                let text = json!({"type":"text","text":words});
                let mut row = claude_reply(&id, n, json!([text]));
                if !stated {
                    row.as_object_mut().unwrap().remove("uuid");
                }
                claude_code.push(row);
                cursor.push(cursor_row("assistant", &text));
                rollout.push(event(n, json!({"type":"agent_message","message":words})));
                rollout.push(message("assistant", "output_text", words, stated));
                events.push(copilot(
                    "assistant.message",
                    &id,
                    n,
                    json!({"content":words}),
                ));
            }
            Turn::Thinks(words) => {
                let thought = json!({"type":"thinking","thinking":words});
                claude_code.push(claude_reply(&id, n, json!([thought])));
                cursor.push(cursor_row("assistant", &thought));
                rollout.push(event(n, json!({"type":"agent_reasoning","text":words})));
                let summary = json!([{"type":"summary_text","text":words}]);
                rollout.push(item(n, json!({"type":"reasoning","summary":summary})));
                let reasoning = json!({"content":"","reasoningText":words});
                events.push(copilot("assistant.message", &id, n, reasoning));
            }
            Turn::Calls(ok) => {
                let call = format!("call-{n}");
                let args = json!({"for":"pears"});
                let start = json!({"type":"tool_use","id":call,"name":"look","input":args});
                let end = json!({"type":"tool_result","tool_use_id":call,
                    "content":"plums","is_error":!ok});
                claude_code.push(claude_reply(&id, n, json!([start])));
                claude_code.push(claude_user(&format!("{id}-result"), n, json!([end])));
                cursor.push(cursor_row("assistant", &start));
                cursor.push(cursor_row("user", &end));

                let invoke = json!({"type":"function_call","name":"look","call_id":call,
                    "arguments":args.to_string()});
                let exit =
                    json!({"type":"exec_command_end","call_id":call,"exit_code":u8::from(!ok)});
                let result = json!({"type":"function_call_output","call_id":call,"output":"plums"});
                rollout.push(item(n, invoke));
                rollout.push(event(n, json!({"type":"token_count","info":{"total":n}})));
                rollout.push(event(n, exit));
                rollout.push(item(n, result));

                events.extend(request(&id, n, "", &call, "look", args));
                let data = json!({"toolCallId":call,"success":ok,"result":"plums"});
                events.push(copilot(
                    "tool.execution_complete",
                    &format!("{id}-end"),
                    n,
                    data,
                ));
            }
            Turn::Notes(words) => {
                let content = json!({"content":words});
                claude_code.push(claude("system", &id, n, content.clone()));
                cursor.push(json!({"type":"turn_ended"}));
                rollout.push(message("developer", "input_text", words, false));
                events.push(copilot("system.notification", &id, n, content));
            }
        }
    }
    [
        ("claude-code", claude_code),
        ("cursor", cursor),
        ("codex", rollout),
        ("copilot", events),
    ]
}

fn story(harness: &str, turns: &[Turn]) -> Vec<Value> {
    let mut story = Vec::new();
    for (n, &turn) in turns.iter().enumerate() {
        match turn {
            Turn::Asks(words, _) => story.push(json!(["user", words, "text", words])),
            Turn::Replies(words, _) => story.push(json!(["assistant", words, "text", words])),
            Turn::Thinks(words) => story.push(json!(["assistant", "", "reasoning", words])),
            Turn::Calls(ok) => {
                let call = format!("call-{n}");
                story.push(json!(["assistant", "", "tool_call", call, {"for":"pears"}]));
                story.push(json!(["", "tool_result", call, "plums", !ok]));
            }
            Turn::Notes(_) if harness == "cursor" => (),
            Turn::Notes(words) => story.push(json!(["system", words, "text", words])),
        }
    }
    story
}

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

fn spoken(harness: &str, text: &str) -> Vec<HistoryConversation> {
    let file = file("s-1");
    match harness {
        "claude-code" => decode_claude_code_log(text, &file, MAX_RECORD_BYTES),
        "codex" => decode_codex_rollout(text, &file, MAX_RECORD_BYTES),
        _ => decode_hook_transcript(text, &file, MAX_RECORD_BYTES).unwrap(),
    }
}

proptest! {
    #[test]
    fn a_session_reads_the_same_from_every_harness_and_what_was_read_stands(
        turns in turns(),
        cut in 0..=100_usize,
    ) {
        for (harness, rows) in recordings(&turns) {
            let text = log(&rows);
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

#[test]
fn only_durable_copilot_requests_suppress_their_execution_start() {
    let mut rows = vec![copilot(
        "session.start",
        "s-0",
        0,
        json!({"sessionId":"cp"}),
    )];
    for (id, n, name, path, text) in [
        ("ephemeral", 1, "read_file", "notes.md", ""),
        ("durable", 3, "write_file", "out.md", "Checking file"),
    ] {
        let args = json!({"path":path});
        let call = format!("call-{id}");
        let [mut message, mut start] = request(id, n, text, &call, name, args);
        if id == "ephemeral" {
            message["ephemeral"] = json!(true);
        }
        start["timestamp"] = json!(at(n + 1));
        rows.extend([message, start]);
    }
    let messages = read("copilot", &file("cp"), &rows);
    let calls: Vec<_> = messages
        .iter()
        .flat_map(|m| m["parts"].as_array().unwrap())
        .filter(|p| p["kind"] == "tool_call")
        .map(|p| json!([p["id"], p["name"]]))
        .collect();
    assert_eq!(
        calls,
        [
            json!(["call-ephemeral", "read_file"]),
            json!(["call-durable", "write_file"])
        ]
    );
    let ids = column(&messages, "messageId");
    assert_eq!(
        ids.iter()
            .filter(|id| *id == "copilot:ephemeral-start")
            .count(),
        1
    );
    assert!(!ids.contains(&json!("copilot:durable-start")));
}
