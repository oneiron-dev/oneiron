//! The session logs of Claude Code, Codex, Cursor and GitHub Copilot through
//! `HistoryFile::agent_messages` and through the import's source contract. Every log here is made
//! up: no agent runs and no sample of one is kept.

use pack_source_import::history::{
    DELEGATING_AGENT, HistoryConversation, HistoryFile, MAX_RECORD_BYTES, decode_claude_code_log,
    decode_codex_rollout, decode_hook_transcript,
};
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

/// A server tool's result carries no flag: its content says when it failed, and nothing says that
/// it went well. In Claude Code's log a client's result leaves the flag out when it is no error;
/// in Cursor's that says nothing.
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
    /// The same of every server tool, whatever its name: a flag it states stands, and without one
    /// its result is an error or unknown.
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

#[test]
fn copilot_ephemeral_request_does_not_suppress_durable_execution_start() {
    let rows = [
        copilot(
            "session.start",
            "s-0",
            0,
            json!({"sessionId": "cp-ephemeral"}),
        ),
        // Ephemeral stream delta carrying a tool request is discarded by `whole`.
        with(
            copilot(
                "assistant.message",
                "m-ephemeral",
                1,
                json!({
                    "content": "",
                    "toolRequests": [{
                        "toolCallId": "call-ephemeral",
                        "name": "read_file",
                        "arguments": {"path": "notes.md"}
                    }]
                }),
            ),
            json!({"ephemeral": true}),
        ),
        // Durable execution_start for the same call must NOT be suppressed by the discarded ephemeral row.
        copilot(
            "tool.execution_start",
            "t-ephemeral",
            2,
            json!({
                "toolCallId": "call-ephemeral",
                "toolName": "read_file",
                "arguments": {"path": "notes.md"}
            }),
        ),
        // Durable assistant.message carrying a second tool request still suppresses its duplicate execution_start.
        copilot(
            "assistant.message",
            "m-durable",
            3,
            json!({
                "content": "Checking file",
                "toolRequests": [{
                    "toolCallId": "call-durable",
                    "name": "write_file",
                    "arguments": {"path": "out.md"}
                }]
            }),
        ),
        copilot(
            "tool.execution_start",
            "t-durable",
            4,
            json!({
                "toolCallId": "call-durable",
                "toolName": "write_file",
                "arguments": {"path": "out.md"}
            }),
        ),
    ];

    let messages = read("copilot", &file("cp-ephemeral"), &rows);
    let calls: Vec<(&str, &str)> = messages
        .iter()
        .flat_map(|message| message["parts"].as_array().into_iter().flatten())
        .filter(|part| part["kind"] == "tool_call")
        .map(|part| {
            (
                part["id"].as_str().expect("call id"),
                part["name"].as_str().expect("call name"),
            )
        })
        .collect();
    assert_eq!(
        calls,
        [
            ("call-ephemeral", "read_file"),
            ("call-durable", "write_file"),
        ]
    );
    assert_eq!(
        messages
            .iter()
            .filter(|m| m["messageId"] == "copilot:t-ephemeral")
            .count(),
        1
    );
    assert_eq!(
        messages
            .iter()
            .filter(|m| m["messageId"] == "copilot:t-durable")
            .count(),
        0
    );
}
