// PORTED FROM crates/oneiron/src/ingest/history/copilot.rs @ fc850abbb26
//! GitHub Copilot session logs, as a hook hands them over (`transcript_path`):
//! VS Code's own transcript (`<workspace storage>/transcripts/<session>.jsonl`)
//! and the Copilot CLI's `session-state/<session>/events.jsonl`.
//!
//! Both write one event per line, `{type, data, id, timestamp, parentId}`,
//! with `agentId` on a subagent's events. The words are in `user.message` and
//! `assistant.message`, whose `data.content` is what the timeline shows; the
//! rest is the session's bookkeeping, tool traffic and reasoning, counted. A
//! user message the harness wrote (a skill's hidden prompt, an autopilot
//! continuation) is counted as injected; one another agent sent is that
//! agent's, never the owner's. Formats: the VS Code writer at
//! `microsoft/vscode@f9350396c4` (`sessionTranscriptService.ts`) and the
//! CLI's events at `github/copilot-sdk@404304416a` (`session-events.ts`).
//! [`whole`] keeps the calls, their results, the reasoning and the notices too.

use std::borrow::Borrow;
use std::collections::HashSet;

use serde_json::Value;

use super::agent::{self, Fields, Kept, Log, Message, Row};
use super::text::{json_record, records, str_field, time_field};
use super::{
    DELEGATING_AGENT, HistoryConversation, HistoryFile, HistoryMessage, HistoryRole, HistorySkips,
    HistoryThreadKind, UNKNOWN_SPEAKER,
};

/// Whether a record is a Copilot event: a dotted `type` and a `data` object.
pub(super) fn is_event(value: &Value) -> bool {
    str_field(value, "type").is_some_and(|kind| kind.contains('.'))
        && value.get("data").is_some_and(Value::is_object)
}

/// One conversation being assembled, with the tool names waiting for the next
/// assistant message.
struct Thread {
    conversation: HistoryConversation,
    pending_tools: Vec<String>,
    /// The line being read, and that of each message kept.
    line: usize,
    lines: Vec<(usize, usize)>,
}

impl Thread {
    fn new(conversation: HistoryConversation) -> Self {
        Self {
            conversation,
            pending_tools: Vec::new(),
            line: 0,
            lines: Vec::new(),
        }
    }

    fn kept(self) -> Kept {
        Kept { conversation: self.conversation, lines: self.lines }
    }

    fn skipped(&mut self) -> &mut HistorySkips {
        &mut self.conversation.skipped
    }

    /// Each message follows the one kept before it: an event's own `parentId`
    /// often names a tool or turn event, which is not kept.
    fn push(&mut self, mut message: HistoryMessage) {
        message.parent_id = self
            .conversation
            .messages
            .last()
            .map(|last| last.native_id.clone());
        match message.role {
            HistoryRole::Assistant => {
                let mut tools = std::mem::take(&mut self.pending_tools);
                tools.append(&mut message.tools);
                message.tools = tools;
            }
            HistoryRole::User => self.pending_tools.clear(),
        }
        if let Some(at) = message.at_ms {
            let started = self.conversation.started_at_ms.get_or_insert(at);
            *started = (*started).min(at);
        }
        self.conversation.messages.push(message);
        self.lines.push((self.line, self.line));
    }

    /// Tool calls label the assistant message they follow, or else the next.
    fn tools(&mut self, names: Vec<String>) {
        match self.conversation.messages.last_mut() {
            Some(last) if last.role == HistoryRole::Assistant => last.tools.extend(names),
            _ => self.pending_tools.extend(names),
        }
    }
}

pub(super) fn decode(text: &str, file: &HistoryFile, record_bytes: usize) -> Vec<HistoryConversation> {
    let starts = text.lines().filter(|line| line.contains("\"session.start\""));
    let session = starts
        .filter_map(|line| json_record(line, record_bytes))
        .find_map(|event| session_id(&event));
    let threads = read(records(text, record_bytes), session.flatten(), file);
    threads.into_iter().map(|kept| kept.conversation).collect()
}

/// What the log's events say: the session's own conversation first, then each
/// subagent's.
fn read<V: Borrow<Value>>(
    rows: impl Iterator<Item = (usize, Option<V>)>,
    session: Option<String>,
    file: &HistoryFile,
) -> Vec<Kept> {
    // The session's own id, from its first event; else the file's (the host
    // names a CLI `events.jsonl` by its session folder).
    let session = session.unwrap_or_else(|| file.stem.clone());
    let id = format!("copilot:{session}");
    let mut main = Thread::new(HistoryConversation::new(
        id.clone(),
        HistoryThreadKind::Main,
        None,
    ));
    // Each subagent's events form its own conversation, in the order it first
    // appears.
    let mut subagents: Vec<(String, Thread)> = Vec::new();

    for (line, event) in rows {
        let Some(event) = event.filter(|event| is_event(event.borrow())) else {
            main.skipped().unreadable += 1;
            continue;
        };
        let event = event.borrow();
        let (thread, delegated) = match str_field(event, "agentId") {
            Some(agent) => {
                let position = match subagents.iter().position(|(key, _)| key == agent) {
                    Some(position) => position,
                    None => {
                        let conversation = HistoryConversation::new(
                            agent_id(&id, agent),
                            HistoryThreadKind::Subagent,
                            Some(id.clone()),
                        );
                        subagents.push((agent.to_owned(), Thread::new(conversation)));
                        subagents.len() - 1
                    }
                };
                (&mut subagents[position].1, true)
            }
            None => (&mut main, false),
        };
        thread.line = line;
        // An event marked ephemeral is a stream delta, never meant to be kept.
        if event.get("ephemeral").and_then(Value::as_bool) == Some(true) {
            thread.skipped().other += 1;
            continue;
        }
        let data = &event["data"];
        match str_field(event, "type").unwrap_or_default() {
            "user.message" => user_event(thread, event, data, delegated),
            "assistant.message" => assistant_event(thread, event, data),
            "assistant.reasoning" => thread.skipped().thinking += 1,
            "tool.execution_complete" => thread.skipped().tool_results += 1,
            "system.message" | "system.notification" => thread.skipped().system += 1,
            "session.start" => {
                let conversation = &mut thread.conversation;
                if conversation.cwd.is_none() {
                    conversation.cwd = data
                        .get("context")
                        .and_then(|context| str_field(context, "cwd"))
                        .map(str::to_owned);
                }
                if let Some(at) = time_field(data, "startTime") {
                    let started = conversation.started_at_ms.get_or_insert(at);
                    *started = (*started).min(at);
                }
                thread.skipped().other += 1;
            }
            _ => thread.skipped().other += 1,
        }
    }
    let mut out = vec![main.kept()];
    out.extend(subagents.into_iter().map(|(_, thread)| thread.kept()));
    out
}

/// The id a `session.start` event gives its session, if any; `None` for every
/// other event.
fn session_id(event: &Value) -> Option<Option<String>> {
    let starts = str_field(event, "type") == Some("session.start");
    starts.then(|| str_field(&event["data"], "sessionId").map(str::to_owned))
}

fn agent_id(id: &str, agent: &str) -> String {
    format!("{id}/agent/{agent}")
}

/// Whether the harness wrote a user message, not a person or an agent.
fn harness_wrote(data: &Value) -> bool {
    let autopilot = data.get("isAutopilotContinuation").and_then(Value::as_bool) == Some(true);
    autopilot || str_field(data, "source").is_some_and(|source| source.starts_with("skill-"))
}

/// Who speaks on the user's side when it is not the person. A subagent's
/// prompts are the delegating agent's.
fn user_side(data: &Value, delegated: bool) -> Option<&'static str> {
    if delegated {
        return Some(DELEGATING_AGENT);
    }
    str_field(data, "source").map(|source| match source.starts_with("agent-") {
        true => DELEGATING_AGENT,
        false => UNKNOWN_SPEAKER,
    })
}

/// A user message: kept when a person or another agent said it, counted when
/// the harness wrote it. A subagent's prompts are the delegating agent's.
fn user_event(thread: &mut Thread, event: &Value, data: &Value, delegated: bool) {
    let (Some(id), Some(content)) = (
        str_field(event, "id"),
        data.get("content").and_then(Value::as_str),
    ) else {
        thread.skipped().unreadable += 1;
        return;
    };
    let attachments = data
        .get("attachments")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    thread.skipped().attachments += u32::try_from(attachments).unwrap_or(u32::MAX);
    if harness_wrote(data) {
        thread.skipped().injected += 1;
        return;
    }
    let said_by = user_side(data, delegated);
    let text = content.trim();
    if text.is_empty() {
        thread.skipped().empty += 1;
        return;
    }
    thread.push(HistoryMessage {
        native_id: format!("copilot:{id}"),
        parent_id: None,
        role: HistoryRole::User,
        text: text.to_owned(),
        at_ms: time_field(event, "timestamp"),
        said_by: said_by.map(str::to_owned),
        tools: Vec::new(),
        alias: None,
        model: None,
    });
}

/// An assistant message: its words kept, its tool requests named on it and
/// counted, its reasoning counted.
fn assistant_event(thread: &mut Thread, event: &Value, data: &Value) {
    let (Some(id), Some(content)) = (
        str_field(event, "id"),
        data.get("content").and_then(Value::as_str),
    ) else {
        thread.skipped().unreadable += 1;
        return;
    };
    let requests = data
        .get("toolRequests")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    thread.skipped().tool_calls += u32::try_from(requests.len()).unwrap_or(u32::MAX);
    let tools: Vec<String> = requests
        .iter()
        .filter_map(|request| str_field(request, "name"))
        .map(str::to_owned)
        .collect();
    let reasoned = ["reasoningText", "reasoningOpaque", "encryptedContent"]
        .iter()
        .any(|key| str_field(data, key).is_some());
    if reasoned {
        thread.skipped().thinking += 1;
    }
    let text = content.trim();
    if text.is_empty() {
        if requests.is_empty() && !reasoned {
            thread.skipped().empty += 1;
        }
        thread.tools(tools);
        return;
    }
    thread.push(HistoryMessage {
        native_id: format!("copilot:{id}"),
        parent_id: None,
        role: HistoryRole::Assistant,
        text: text.to_owned(),
        at_ms: time_field(event, "timestamp"),
        said_by: None,
        tools,
        alias: None,
        model: None,
    });
}

/// The log's events whole, in its order: what was said and thought, each call
/// once, what came back, and the harness's notices. Turns, hooks, stream deltas
/// and the like are no messages.
pub(super) fn whole(rows: Vec<Row<'_>>, file: &HistoryFile) -> Log {
    let session = rows.iter().find_map(|row| session_id(&row.value)).flatten();
    let start = rows.iter().find(|row| str_field(&row.value, "type") == Some("session.start"));
    let branch = start.and_then(|row| row.value.pointer("/data/context/branch")?.as_str());
    let branch = branch.map(str::to_owned);
    let (threads, mut said) = agent::said(read(rows.iter().map(Row::record), session, file));
    // The calls that retained durable messages ask for. The start of one is its second telling.
    let mut asked: HashSet<String> = rows
        .iter()
        .filter(|row| row.value.get("ephemeral").and_then(Value::as_bool) != Some(true))
        .flat_map(|row| requests(&row.value))
        .collect();
    let mut messages = Vec::new();
    for row in rows {
        if row.value.get("ephemeral").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let said = said.remove(&row.line);
        let main = &threads[0].native_id;
        let agent = str_field(&row.value, "agentId").map(|agent| agent_id(main, agent));
        let thread = agent.and_then(|id| threads.iter().position(|thread| thread.native_id == id));
        let fallback_id = format!("{main}#L{}", row.line);
        let Some(mut message) = unsaid(row, fallback_id, thread.is_some(), &mut asked) else {
            continue;
        };
        message.thread = thread.unwrap_or_default();
        message.branch.clone_from(&branch);
        if let Some(said) = said {
            message.say(said.message);
        }
        messages.push(message);
    }
    Log { threads, messages }
}

/// The ids of the calls an event asks for.
fn requests(event: &Value) -> Vec<String> {
    let requests = event.pointer("/data/toolRequests").and_then(Value::as_array);
    let ids = requests.into_iter().flatten().filter_map(|request| str_field(request, "toolCallId"));
    ids.map(str::to_owned).collect()
}

/// An event before the text reader's word on what was said on it; `None` for
/// bookkeeping.
fn unsaid(
    mut row: Row<'_>,
    fallback_id: String,
    delegated: bool,
    asked: &mut HashSet<String>,
) -> Option<Message> {
    let id = |name| str_field(&row.value, name).map(|id| format!("copilot:{id}"));
    let mut message = Message {
        id: id("id").unwrap_or(fallback_id),
        parent_id: id("parentId"),
        at_ms: time_field(&row.value, "timestamp"),
        ..Message::default()
    };
    let host_wrote = harness_wrote(&row.value["data"]);
    let side = user_side(&row.value["data"], delegated);
    let kind = str_field(&row.value, "type")?.to_owned();
    let mut fields = row.fields();
    let mut data = agent::inner(&mut fields, "data");
    let content = agent::taken(&mut data, "content");
    let (role, parts) = match kind.as_str() {
        "user.message" => {
            let mut parts = agent::texts(content);
            parts.extend(attachments(&mut data));
            ("user", parts)
        }
        "assistant.message" => {
            message.model = agent::taken(&mut data, "model");
            let mut parts = Vec::from_iter(thought(&mut data));
            parts.extend(agent::texts(content));
            parts.extend(asks(&mut data, row.raw));
            ("assistant", parts)
        }
        "assistant.reasoning" => {
            let thought = agent::reasoning(content.into(), Fields::new());
            ("assistant", vec![thought])
        }
        "tool.user_requested" | "tool.execution_start" => {
            let call = data.get("toolCallId").and_then(Value::as_str);
            if call.is_some_and(|call| !asked.insert(call.to_owned())) {
                return None;
            }
            // The person ran the tool, or the log lacks the message that asked for it.
            let role = if kind == "tool.user_requested" { "user" } else { "assistant" };
            let name = data.remove("toolName");
            (role, vec![asks_for(&mut data, name, row.raw, "/data")])
        }
        "tool.execution_complete" => ("tool", vec![returned(&mut data)]),
        "system.message" | "system.notification" => ("system", agent::texts(content)),
        // What ties a subagent to the call that started it.
        kind if kind.starts_with("subagent.") => ("system", Vec::new()),
        _ => return None,
    };
    message.role = role.to_owned();
    if kind == "system.message" {
        message.role = agent::taken(&mut data, "role").unwrap_or(message.role);
    }
    message.parts = parts;
    agent::put_back(&mut fields, "data", data);
    fields.remove("parentId");
    message.stated = fields;
    message.leave(host_wrote, side);
    Some(message)
}

/// The files a user message brings, a picture as one and any other whole.
fn attachments(data: &mut Fields) -> Vec<Value> {
    let Some(Value::Array(attachments)) = data.remove("attachments") else {
        return Vec::new();
    };
    let part = |attachment| match attachment {
        Value::Object(file) => {
            let of = |name: &str| file.get(name).and_then(Value::as_str).unwrap_or_default();
            let picture = of("type") == "image" || of("mimeType").starts_with("image/");
            if picture { agent::image(file) } else { agent::other(file) }
        }
        stated => agent::other(Fields::from_iter([("value".to_owned(), stated)])),
    };
    attachments.into_iter().map(part).collect()
}

/// The thought a message carries, legible, sealed or both.
fn thought(data: &mut Fields) -> Option<Value> {
    let text = agent::taken(data, "reasoningText");
    let mut sealed = Fields::new();
    // Under the names the other wires seal theirs by.
    for (name, known) in [("reasoningOpaque", "data"), ("encryptedContent", "encrypted_content")] {
        let stated = agent::taken(data, name).filter(|stated| !stated.is_empty());
        sealed.extend(stated.map(|stated| (known.to_owned(), Value::String(stated))));
    }
    let thought = text.as_ref().is_some_and(|text| !text.is_empty()) || !sealed.is_empty();
    thought.then(|| agent::reasoning(text.into(), sealed))
}

/// The calls a message asks for, in its order.
fn asks(data: &mut Fields, raw: &str) -> Vec<Value> {
    let Some(Value::Array(requests)) = data.remove("toolRequests") else {
        return Vec::new();
    };
    let part = |(at, request)| match request {
        Value::Object(mut request) => {
            let name = request.remove("name");
            let call = asks_for(&mut request, name, raw, &format!("/data/toolRequests/{at}"));
            agent::beside(call, agent::plain(request, "function"))
        }
        stated => agent::other(Fields::from_iter([("value".to_owned(), stated)])),
    };
    requests.into_iter().enumerate().map(part).collect()
}

/// The call that `asked`, which stands at `path` in the line `raw`, asks for.
fn asks_for(asked: &mut Fields, name: Option<Value>, raw: &str, path: &str) -> Value {
    let id = asked.remove("toolCallId");
    let input = asked.remove("arguments").unwrap_or_default();
    let spelled = agent::spelled(raw, &format!("{path}/arguments"));
    agent::call(id, name.unwrap_or_default(), input, spelled, Fields::new())
}

/// What a finished call gave back: its result, or the error where it has none.
fn returned(data: &mut Fields) -> Value {
    let id = data.remove("toolCallId");
    let is_error = data.remove("success").and_then(|done| done.as_bool()).map(|done| !done);
    let result = data.remove("result").filter(|result| !result.is_null());
    let output = result.or_else(|| data.remove("error")).unwrap_or_default();
    agent::returned(id, output, is_error, Fields::new())
}
