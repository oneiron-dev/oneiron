// PORTED FROM crates/oneiron/src/ingest/history/cursor.rs @ fc850abbb26
//! Cursor agent transcripts, as its hooks hand them over (`transcript_path`),
//! seen at `~/.cursor/projects/<folder>/agent-transcripts/<id>/<id>.jsonl`.
//!
//! Cursor publishes no schema for this file. The reader decodes only what a
//! dated public sample shows (forum.cursor.com/t/166592/7, 2026-07-27): one
//! line per message, `{role, message: {content: [blocks]}}`, with `text` and
//! `tool_use` blocks and no ids or times, and, in older sessions, a
//! `{type: "turn_ended"}` line. Other fields are ignored; a line of any other
//! shape is counted unreadable. A user block wraps the person's words in
//! `<user_query>`, after a `<timestamp>` the host added; only the words are
//! kept. With no ids to go by, each message's id chains from the one before it,
//! as Codex's id-less messages do, so a log that grows keeps its earlier ids.
//! [`whole`] keeps every message's blocks.

use std::borrow::Borrow;

use serde_json::Value;

use super::agent::{self, Kept, Log, Message, Places, Row};
use super::codex::chained_id;
use super::text::{join_texts, records, str_field};
use super::{
    DELEGATING_AGENT, HistoryConversation, HistoryFile, HistoryMessage, HistoryRole, HistoryThreadKind,
};

/// Whether a record is a Cursor transcript line: a message, or the end of a
/// turn.
pub(super) fn is_record(value: &Value) -> bool {
    message_role(value).is_some() || turn_ended(value)
}

/// Whether a record is a message, whoever's: [`whole`] keeps a system's too.
pub(super) fn is_message(value: &Value) -> bool {
    str_field(value, "role").is_some() && value.get("message").is_some_and(Value::is_object)
}

fn message_role(value: &Value) -> Option<HistoryRole> {
    if !value.get("message").is_some_and(Value::is_object) {
        return None;
    }
    match str_field(value, "role")? {
        "user" => Some(HistoryRole::User),
        "assistant" => Some(HistoryRole::Assistant),
        _ => None,
    }
}

fn turn_ended(value: &Value) -> bool {
    str_field(value, "type") == Some("turn_ended") && value.get("role").is_none()
}

pub(super) fn decode(text: &str, file: &HistoryFile, record_bytes: usize) -> Vec<HistoryConversation> {
    vec![read(records(text, record_bytes), file).conversation]
}

fn read<V: Borrow<Value>>(rows: impl Iterator<Item = (usize, Option<V>)>, file: &HistoryFile) -> Kept {
    let id = format!("cursor:{}", file.stem);
    let mut conversation = HistoryConversation::new(id.clone(), HistoryThreadKind::Main, None);
    // The id the next message chains from: the conversation's, then each kept
    // message's in turn. Tool-only lines do not move it.
    let mut previous = id;
    let mut pending_tools: Vec<String> = Vec::new();
    let mut lines = Vec::new();

    for (line, value) in rows {
        let Some(value) = value else {
            conversation.skipped.unreadable += 1;
            continue;
        };
        let value = value.borrow();
        if turn_ended(value) {
            conversation.skipped.other += 1;
            continue;
        }
        let (Some(role), Some(blocks)) = (
            message_role(value),
            value
                .get("message")
                .and_then(|message| message.get("content"))
                .and_then(Value::as_array),
        ) else {
            conversation.skipped.unreadable += 1;
            continue;
        };
        let mut texts: Vec<&str> = Vec::new();
        let mut tools: Vec<String> = Vec::new();
        for block in blocks {
            match str_field(block, "type") {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        texts.push(match role {
                            HistoryRole::User => user_words(text),
                            HistoryRole::Assistant => text,
                        });
                    }
                }
                Some("tool_use") => {
                    conversation.skipped.tool_calls += 1;
                    if let Some(name) = str_field(block, "name") {
                        tools.push(name.to_owned());
                    }
                }
                _ => conversation.skipped.other += 1,
            }
        }
        let text = join_texts(&texts);
        if text.is_empty() {
            if tools.is_empty() {
                conversation.skipped.empty += 1;
            } else {
                // Tool calls label the assistant message they follow, or else
                // the next.
                match conversation.messages.last_mut() {
                    Some(last) if last.role == HistoryRole::Assistant => last.tools.extend(tools),
                    _ => pending_tools.extend(tools),
                }
            }
            continue;
        }
        let native_id = format!("cursor:{}", chained_id(role, &previous));
        let parent_id = conversation
            .messages
            .last()
            .map(|last| last.native_id.clone());
        let tools = match role {
            HistoryRole::Assistant => {
                let mut all = std::mem::take(&mut pending_tools);
                all.extend(tools);
                all
            }
            HistoryRole::User => {
                pending_tools.clear();
                Vec::new()
            }
        };
        previous.clone_from(&native_id);
        conversation.messages.push(HistoryMessage {
            native_id,
            parent_id,
            role,
            text,
            at_ms: None,
            said_by: None,
            tools,
            alias: None,
            model: None,
        });
        lines.push((line, line));
    }
    Kept { conversation, lines }
}

/// The transcript's messages whole, in its order, those without a word too: a
/// call names the tool and holds its input, and has an id or a result only
/// where the transcript gives one. Ends of turns are no messages. In a
/// subagent's transcript, which its file alone tells, the agent that delegated
/// the task speaks on the user's side.
pub(super) fn whole(rows: Vec<Row<'_>>, file: &HistoryFile) -> Log {
    let mut kept = read(rows.iter().map(Row::record), file);
    kept.conversation.parent = file.parent.as_ref().map(|parent| format!("cursor:{parent}"));
    let side = file.parent.as_ref().map(|_| DELEGATING_AGENT);
    let (threads, mut said) = agent::said(vec![kept]);
    let mut places = Places::of(threads[0].native_id.clone());
    let mut messages = Vec::new();
    for mut row in rows.into_iter().filter(|row| is_message(&row.value)) {
        let mut stated = row.fields();
        let mut inner = agent::inner(&mut stated, "message");
        let content = inner.remove("content").unwrap_or_default();
        agent::put_back(&mut stated, "message", inner);
        let mut message = Message {
            role: agent::taken(&mut stated, "role").unwrap_or_default(),
            parts: agent::parts(content, row.raw, "/message/content", None),
            stated,
            ..Message::default()
        };
        message.leave(false, side);
        if let Some(said) = said.remove(&row.line) {
            places.follow(&said.message);
            message.say(said.message);
            if message.role == "user" {
                message.speaker = side.map(str::to_owned);
            }
        } else {
            message.id = places.id(&message.role);
        }
        messages.push(message);
    }
    Log { threads, messages }
}

/// The person's words in a user text block: inside `<user_query>` when the
/// block wraps them, else the block less a leading `<timestamp>`.
fn user_words(text: &str) -> &str {
    if let Some((_, rest)) = text.split_once("<user_query>") {
        return rest
            .split_once("</user_query>")
            .map_or(rest, |(words, _)| words);
    }
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix("<timestamp>")
        && let Some((_, words)) = rest.split_once("</timestamp>")
    {
        return words;
    }
    text
}
