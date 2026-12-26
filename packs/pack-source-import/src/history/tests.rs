//! The cases of the old history tests (`crates/oneiron/src/ingest/history/tests.rs`) that a decoder alone decides.

use super::*;

fn file(stem: &str) -> HistoryFile {
    HistoryFile { stem: stem.to_owned(), parent: None }
}

fn thread_of<'a>(conversations: &'a [HistoryConversation], native: &str) -> &'a str {
    conversations
        .iter()
        .find(|conversation| conversation.messages.iter().any(|message| message.native_id == native))
        .map(|conversation| conversation.native_id.as_str())
        .expect("message decoded")
}

/// One ChatGPT conversation with mapping nodes `(id, parent, role, time, text)`; children in the given order.
fn chatgpt_export(nodes: &[(&str, Option<&str>, &str, f64, &str)]) -> String {
    let mapping: serde_json::Map<String, serde_json::Value> = nodes
        .iter()
        .map(|(id, parent, role, time, text)| {
            let children: Vec<&str> =
                nodes.iter().filter(|node| node.1 == Some(*id)).map(|node| node.0).collect();
            let message = (!role.is_empty()).then(|| {
                serde_json::json!({"id": id, "author": {"role": role}, "create_time": time,
                    "content": {"content_type": "text", "parts": [text]}, "recipient": "all"})
            });
            ((*id).to_owned(), serde_json::json!({"id": id, "parent": parent, "children": children, "message": message}))
        })
        .collect();
    serde_json::json!([{"conversation_id": "c-1", "title": "A trip", "create_time": 1_757_840_000.0, "mapping": mapping}])
        .to_string()
}

/// Astra 1310 #4, Greptile 1310 (`chatgpt.rs:94`): a regeneration with no time does not take the first answer's
/// place; what was asked after the first answer stays in its thread, the regeneration starts a branch.
#[test]
fn a_chatgpt_regeneration_without_a_time_does_not_take_the_first_answers_place() {
    let nodes = [
        ("root", None, "", 0.0, ""),
        ("u1", Some("root"), "user", 1_757_840_010.0, "Is the coast a good day trip?"),
        ("a1", Some("u1"), "assistant", 1_757_840_015.0, "Yes, fifteen minutes by train."),
        ("a1b", Some("u1"), "assistant", f64::NAN, "Yes; the slower train is cheaper."),
        ("u2", Some("a1"), "user", 1_757_926_400.0, "Which car has the window seats?"),
    ];
    let conversations = decode_chatgpt_export(&chatgpt_export(&nodes), MAX_RECORD_BYTES).expect("decode");
    assert_eq!(thread_of(&conversations, "u2"), thread_of(&conversations, "a1"));
    assert_eq!(thread_of(&conversations, "a1"), "c-1");
    assert_eq!(thread_of(&conversations, "a1b"), "c-1/branch/a1b");
    let branch = conversations.iter().find(|c| c.native_id == "c-1/branch/a1b").expect("branch");
    assert_eq!((branch.kind, branch.parent.as_deref()), (HistoryThreadKind::Branch, Some("c-1")));
}

/// A document that is not an export's layout is refused, never landed as nothing.
#[test]
fn an_export_without_conversations_is_refused() {
    let refused = decode_claude_export(r#"{"projects": []}"#, MAX_RECORD_BYTES).expect_err("no conversations");
    assert_eq!(refused, IngestError::InvalidDocumentField { source_id: "claude", path: "conversations".into() });
    assert!(matches!(decode_chatgpt_export("[{", MAX_RECORD_BYTES), Err(IngestError::InvalidDocument { .. })));
}

/// An older response-only request, then a newer turn whose item and event both say "continue": the newer event
/// belongs to the newer item; the older request is not rewritten with it, nor "continue" kept twice.
#[test]
fn a_codex_item_without_an_event_keeps_its_own_words() {
    let rollout = [
        r#"{"timestamp":"2026-09-20T10:00:00.000Z","type":"session_meta","payload":{"id":"s-1","timestamp":"2026-09-20T10:00:00.000Z"}}"#,
        r#"{"timestamp":"2026-09-20T10:00:01.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Please continue after checking the CSV parser"}]}}"#,
        r#"{"timestamp":"2026-09-20T10:00:05.000Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"The parser is fine."}]}}"#,
        r#"{"timestamp":"2026-09-20T10:01:00.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"continue"}]}}"#,
        r#"{"timestamp":"2026-09-20T10:01:00.001Z","type":"event_msg","payload":{"type":"user_message","message":"continue","images":[]}}"#,
    ]
    .join("\n");
    let conversations = decode_codex_rollout(&rollout, &file("rollout-s-1"), MAX_RECORD_BYTES);
    let users: Vec<&str> = conversations[0]
        .messages
        .iter()
        .filter(|message| message.role == HistoryRole::User)
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(users, ["Please continue after checking the CSV parser", "continue"]);
    assert_eq!(conversations[0].skipped.duplicates, 1);
    // The id of a message the rollout gave none is the old rule's: side and previous id, hashed.
    assert!(conversations[0].messages.iter().all(|message| !message.native_id.is_empty()));
}

/// A hook's transcript that is neither reader's is refused with its count of lines; an empty one holds nothing.
#[test]
fn a_hook_transcript_of_neither_reader_is_refused_with_its_line_count() {
    assert_eq!(decode_hook_transcript("\n  \n", &file("t"), MAX_RECORD_BYTES), Ok(Vec::new()));
    let refused = decode_hook_transcript("not json\n{\"x\":1}\n", &file("t"), MAX_RECORD_BYTES).expect_err("neither reader's");
    assert!(matches!(refused, IngestError::UnsupportedSchema { source_id: HOOK_TRANSCRIPT_SOURCE_ID, ref found, .. }
        if found.starts_with("2 unreadable")));
}

/// The record bound is the Setting's value (`import.parse.bounds.record_bytes`): a line past it is not parsed and is
/// counted as unreadable; a conversation of an export past it refuses the export.
#[test]
fn a_record_past_the_settings_bound_is_not_parsed() {
    let line = r#"{"type":"user","uuid":"u-1","sessionId":"s-1","message":{"role":"user","content":"Plan the move"}}"#;
    assert_eq!(decode_claude_code_log(line, &file("s-1"), MAX_RECORD_BYTES)[0].messages.len(), 1);
    let bounded = decode_claude_code_log(line, &file("s-1"), 16);
    assert!(bounded.iter().all(|conversation| conversation.messages.is_empty()));
    let export = r#"[{"uuid": "c-1", "name": "A chat", "chat_messages": []}]"#;
    assert!(decode_claude_export(export, MAX_RECORD_BYTES).is_ok());
    assert!(matches!(decode_claude_export(export, 16), Err(IngestError::InvalidDocument { .. })));
}

/// Each history whose source states the model that wrote a reply hands it on with the reply, and a switch of the
/// model mid-session shows on the turns after it: Claude Code's `message.model`, a Codex rollout's latest
/// `turn_context` before the reply, a ChatGPT export's `metadata.model_slug`. A user's turn states none, nor does a
/// `<synthetic>` reply land.
#[test]
fn each_history_that_states_the_model_of_a_reply_hands_it_on_with_the_reply_and_a_switch_shows_on_the_turns_after_it() {
    let models = |conversations: &[HistoryConversation]| -> Vec<(HistoryRole, Option<String>)> { conversations[0].messages.iter().map(|message| (message.role, message.model.clone())).collect() };
    let claude_code = [
        r#"{"type":"user","uuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:00Z","message":{"role":"user","content":"Plan the move"}}"#,
        r#"{"type":"assistant","uuid":"a-1","parentUuid":"u-1","sessionId":"s-1","timestamp":"2026-09-20T10:00:02Z","message":{"role":"assistant","model":"stand-in-model-a","content":[{"type":"text","text":"Here is a plan."}]}}"#,
        r#"{"type":"user","uuid":"u-2","parentUuid":"a-1","sessionId":"s-1","timestamp":"2026-09-20T10:01:00Z","message":{"role":"user","content":"Shorter"}}"#,
        r#"{"type":"assistant","uuid":"a-2","parentUuid":"u-2","sessionId":"s-1","timestamp":"2026-09-20T10:01:02Z","message":{"role":"assistant","model":"stand-in-model-b","content":[{"type":"text","text":"A plan."}]}}"#,
    ]
    .join("\n");
    let a = || Some("stand-in-model-a".to_owned());
    let b = || Some("stand-in-model-b".to_owned());
    let (user, assistant) = (HistoryRole::User, HistoryRole::Assistant);
    assert_eq!(models(&decode_claude_code_log(&claude_code, &file("s-1"), MAX_RECORD_BYTES)), [(user, None), (assistant, a()), (user, None), (assistant, b())]);
    let codex = [
        r#"{"timestamp":"2026-09-20T10:00:00.000Z","type":"session_meta","payload":{"id":"s-1","timestamp":"2026-09-20T10:00:00.000Z"}}"#,
        r#"{"timestamp":"2026-09-20T10:00:00.500Z","type":"turn_context","payload":{"cwd":"/work","model":"stand-in-model-a"}}"#,
        r#"{"timestamp":"2026-09-20T10:00:01.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Plan the move"}]}}"#,
        r#"{"timestamp":"2026-09-20T10:00:05.000Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Here is a plan."}]}}"#,
        r#"{"timestamp":"2026-09-20T10:00:59.000Z","type":"turn_context","payload":{"cwd":"/work","model":"stand-in-model-b"}}"#,
        r#"{"timestamp":"2026-09-20T10:01:00.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Shorter"}]}}"#,
        r#"{"timestamp":"2026-09-20T10:01:05.000Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"A plan."}]}}"#,
    ]
    .join("\n");
    let rollout = decode_codex_rollout(&codex, &file("rollout-s-1"), MAX_RECORD_BYTES);
    assert_eq!(models(&rollout), [(user, None), (assistant, a()), (user, None), (assistant, b())]);
    let unstated = decode_codex_rollout(&codex.replace(r#","model":"stand-in-model-a""#, "").replace(r#","model":"stand-in-model-b""#, ""), &file("rollout-s-1"), MAX_RECORD_BYTES);
    assert_eq!(rollout[0].skipped, unstated[0].skipped, "a turn context is counted as before: only its model is kept");
    assert!(unstated[0].messages.iter().all(|message| message.model.is_none()));
    let mut chatgpt: serde_json::Value = serde_json::from_str(&chatgpt_export(&[("root", None, "", 0.0, ""), ("u-1", Some("root"), "user", 1.0, "Plan the move"), ("a-1", Some("u-1"), "assistant", 2.0, "Here is a plan.")])).expect("json");
    chatgpt[0]["mapping"]["a-1"]["message"]["metadata"] = serde_json::json!({"model_slug": "stand-in-model-a"});
    chatgpt[0]["mapping"]["u-1"]["message"]["metadata"] = serde_json::json!({"model_slug": "stand-in-model-a"});
    assert_eq!(models(&decode_chatgpt_export(&chatgpt.to_string(), MAX_RECORD_BYTES).expect("decode")), [(user, None), (assistant, a())]);
}

#[test]
fn claude_code_inline_sidechain_queue_does_not_steal_main_prompt() {
    let log = [
        // Main enqueues a prompt while busy.
        r#"{"type":"queue-operation","operation":"enqueue","content":"Main follow-up","timestamp":"2026-09-20T10:00:01Z"}"#,
        // Sidechain dequeues with an empty sidechain queue: must NOT steal main's queued prompt.
        r#"{"type":"queue-operation","operation":"dequeue","isSidechain":true,"agentId":"helper-a","timestamp":"2026-09-20T10:00:02Z"}"#,
        // Sidechain enqueues & dequeues "Shared phrase" with no sidechain copy: main's later user line must NOT swallow it.
        r#"{"type":"queue-operation","operation":"enqueue","content":"Shared phrase","isSidechain":true,"agentId":"helper-a","timestamp":"2026-09-20T10:00:03Z"}"#,
        r#"{"type":"queue-operation","operation":"dequeue","isSidechain":true,"agentId":"helper-a","timestamp":"2026-09-20T10:00:04Z"}"#,
        r#"{"type":"user","uuid":"u-main-same","timestamp":"2026-09-20T10:00:05Z","message":{"role":"user","content":"Shared phrase"}}"#,
        // Sidechain enqueues & dequeues a prompt that DOES have a sidechain user copy: must deduplicate and alias it on the sidechain.
        r#"{"type":"queue-operation","operation":"enqueue","content":"Sidechain copied","isSidechain":true,"agentId":"helper-a","timestamp":"2026-09-20T10:00:06Z"}"#,
        r#"{"type":"queue-operation","operation":"dequeue","isSidechain":true,"agentId":"helper-a","timestamp":"2026-09-20T10:00:07Z"}"#,
        r#"{"type":"user","uuid":"u-side-copy","isSidechain":true,"agentId":"helper-a","timestamp":"2026-09-20T10:00:08Z","message":{"role":"user","content":"Sidechain copied"}}"#,
        // Main now dequeues its own prompt.
        r#"{"type":"queue-operation","operation":"dequeue","timestamp":"2026-09-20T10:00:09Z"}"#,
    ]
    .join("
");

    let conversations = decode_claude_code_log(&log, &file("sess-1"), MAX_RECORD_BYTES);
    assert_eq!(conversations.len(), 2);
    let main = &conversations[0];
    let side = &conversations[1];
    assert_eq!(main.native_id, "sess-1");
    assert_eq!(side.native_id, "sess-1/sidechain/helper-a");

    let main_texts: Vec<&str> = main.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(main_texts, ["Shared phrase", "Main follow-up"]);
    assert_eq!(main.messages[0].alias, None);

    let side_texts: Vec<&str> = side.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(side_texts, ["Shared phrase", "Sidechain copied"]);
    assert_eq!(side.messages[1].native_id, "u-side-copy");
    assert_eq!(side.messages[1].alias.as_deref(), Some("sess-1#L5"));
    assert_eq!(side.skipped.duplicates, 1);
}
