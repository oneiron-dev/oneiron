// PORTED FROM crates/oneiron/src/ingest/history/codex.rs @ fc850abbb26
//! Codex session rollouts: one JSONL file per session under
//! `sessions/YYYY/MM/DD/`.
//!
//! A current rollout wraps each line as `{timestamp, type, payload}`:
//! `session_meta` first, then response items (what went to and from the model)
//! and events (what the app showed). One message is often recorded twice: as a
//! response item, and as an event (a `user_message` / `agent_message`, one per
//! content block, or a completed `UserMessage` / `AgentMessage` item). The app
//! also wraps what the person typed in context it attached, and sends whole
//! context blocks (instructions, environment, plugin listings) as user items.
//! Both representations are cleared of that context first, then each message
//! is kept once: the response item's id and time, the person's words. An
//! event is paired only within its item's emission group, the lines between
//! the item before and the item after, so the same words said again later
//! stay their own message. A legacy rollout begins with `{id, timestamp,
//! instructions}` and holds bare response items with no time of their own.
//!
//! A forked or spawned thread's rollout begins with a copy of its parent's
//! history: the parent's meta line again, then its items. Items keep their ids
//! there, so the import ledger lands them once. A message with no id gets one
//! chained from the id of the message before it, which the copy reproduces,
//! so it too lands once. The words are not part of it: a corrected message
//! keeps its id, and lands as a revision. A reply is logged as its event just
//! before its item, so a log read in between holds the event alone, which
//! takes a chained id; once the item is logged, the message keeps that id as
//! its alias beside the item's own.
//!
//! [`whole`] keeps every response item, a message of its own each, and what an
//! event says of one on the message it repeats.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use serde_json::{Value, json};

use super::agent::{self, Fields, Kept, Log, Message, Places, Row, Said};
use super::text::{join_texts, records, str_field, time_field};
use super::{
    DELEGATING_AGENT, HistoryConversation, HistoryFile, HistoryMessage, HistoryRole, HistorySkips,
    HistoryThreadKind, UNKNOWN_SPEAKER,
};

/// How far apart (in lines) an event and the response item wrapping it may be.
const WRAPPED_PAIR_WINDOW: usize = 200;

/// Wrappers the Codex clients put around what the person typed: the IDE
/// extension's context (active file, selection, open tabs) and the files the
/// person mentioned. The request follows [`REQUEST_HEADER`].
const WRAPPER_HEADERS: [&str; 2] = [
    "# Context from my IDE setup:",
    "# Files mentioned by the user:",
];
const REQUEST_HEADER: &str = "## My request for Codex:";

/// Blocks the Codex clients add on the user side: environment, instructions,
/// plugin and skill listings, browser and app context, delegation and agent
/// notices. A user item made only of these is context, not typed words.
const CONTEXT_TAGS: [&str; 16] = [
    "environment_context",
    "user_instructions",
    "recommended_plugins",
    "in-app-browser-context",
    "codex_delegation",
    "codex_internal_context",
    "image",
    "skill",
    "subagent_notification",
    "user_action",
    "external_codex_apps_open_page",
    "turn_aborted",
    "heartbeat",
    "user_shell_command",
    "permissions",
    "app-context",
];

/// The instructions a client sends as a user item for an `AGENTS.md`.
const AGENTS_INSTRUCTIONS_HEADER: &str = "# AGENTS.md instructions for ";

/// A message as one representation recorded it.
struct Candidate {
    line: usize,
    role: HistoryRole,
    text: String,
    /// The response item's text blocks, which classic events echo one each.
    blocks: Vec<String>,
    id: Option<String>,
    at_ms: Option<u64>,
}

#[derive(Default)]
struct Rollout {
    session: Option<String>,
    /// Every meta line's session id by line: the file's own first, then the
    /// parent's a copied history carries.
    metas: Vec<(usize, String)>,
    /// The line a forked or spawned thread's own history starts at; the lines
    /// before it are its parent's, copied.
    own_history_from: Option<usize>,
    /// Every meta line's thread, in file order: the file's own, then each
    /// parent whose history a copy carries.
    threads: Vec<Thread>,
    spawned_by: Option<String>,
    forked_from: Option<String>,
    started_at_ms: Option<u64>,
    responses: Vec<Candidate>,
    events: Vec<Candidate>,
    /// The folder the session ran in and its branch, from the file's own meta.
    cwd: Option<String>,
    branch: Option<String>,
    /// Tool calls by line, to label the assistant message they belong to.
    tool_calls: Vec<(usize, String)>,
    /// The model each `turn_context` line states, by line: a reply is the latest one's before it.
    models: Vec<(usize, String)>,
    skipped: HistorySkips,
}

/// A thread a rollout holds words of.
struct Thread {
    /// Its meta line.
    line: usize,
    /// The thread it was spawned or forked from.
    parent: Option<String>,
    /// A parent agent spawned it, so its own user messages are that agent's.
    spawned: bool,
    /// The line its own history starts at: its meta line plus its own start
    /// ordinal. `None` when it names none: its own history starts somewhere
    /// past its meta line.
    own_from: Option<usize>,
    /// It is the file's own thread, or the parent of the resolved thread
    /// before it: every copy between it and the file's own thread is present.
    resolved: bool,
}

/// Who said the user message at `line` when it was not the owner. Copies
/// nest, so each copied parent's own history ends where the thread that
/// copied it starts its own, and the thread whose own history holds the line
/// decides. Words are the owner's (`None`) only when a thread no agent spawned
/// provably holds them: its own known range, or a root thread's whole span,
/// and only through an unbroken chain of copies. They are the delegating
/// agent's when a spawned thread's own range provably holds them: its start
/// is known, and so is every start after it. Anything else (a spawned
/// thread's span past an unknown start, copied history whose thread's meta
/// the copy left out, a broken chain) is [`UNKNOWN_SPEAKER`]: left out of
/// extraction like an agent's, never the owner's, and landed again once a
/// later import knows who said it. A rollout with no meta names no spawn at
/// all: its words are the owner's.
fn said_by(threads: &[Thread], line: usize) -> Option<&'static str> {
    let mut end = usize::MAX;
    // Every thread before this one names where its own history starts, so
    // `end` is where this one's own history ends.
    let mut bounded = true;
    let mut owners = threads.is_empty();
    for thread in threads {
        match thread.own_from {
            Some(start) if (start..end).contains(&line) => {
                return match (thread.resolved, thread.spawned) {
                    (true, false) => None,
                    (true, true) if bounded => Some(DELEGATING_AGENT),
                    _ => Some(UNKNOWN_SPEAKER),
                };
            }
            Some(start) => end = end.min(start),
            None if (thread.line..end).contains(&line) => {
                if thread.spawned {
                    return Some(UNKNOWN_SPEAKER);
                }
                bounded = false;
                owners |= thread.resolved && thread.parent.is_none();
            }
            None => {}
        }
    }
    (!owners).then_some(UNKNOWN_SPEAKER)
}

/// The thread that spawned this one, at the top level in current rollouts and
/// under its subagent source in earlier ones.
fn spawned_by(payload: &Value) -> Option<&str> {
    str_field(payload, "parent_thread_id").or_else(|| {
        payload
            .pointer("/source/subagent/thread_spawn/parent_thread_id")
            .and_then(Value::as_str)
    })
}

pub(super) fn decode(text: &str, file: &HistoryFile, record_bytes: usize) -> Vec<HistoryConversation> {
    let mut rollout = Rollout::read(records(text, record_bytes));
    vec![rollout.conversation(file).conversation]
}

/// The text blocks of a content value; images are counted.
fn content_blocks(content: Option<&Value>, skipped: &mut HistorySkips) -> Vec<String> {
    match content {
        Some(Value::String(text)) => vec![text.trim().to_owned()],
        Some(Value::Array(blocks)) => {
            let mut texts = Vec::new();
            for block in blocks {
                match str_field(block, "type") {
                    Some("input_text" | "output_text" | "text" | "Text") => {
                        texts.extend(str_field(block, "text").map(|text| text.trim().to_owned()));
                    }
                    Some("input_image" | "image" | "local_image") => skipped.attachments += 1,
                    _ => skipped.other += 1,
                }
            }
            texts
        }
        _ => Vec::new(),
    }
}

/// The opening `<tag>` of `text` when it is one of [`CONTEXT_TAGS`], with
/// the rest of `text` after that block's closing tag.
fn strip_context_block(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('<')?;
    let tag = CONTEXT_TAGS.iter().find(|tag| {
        rest.strip_prefix(**tag)
            .is_some_and(|after| after.starts_with(['>', ' ', '\n']))
    })?;
    let close = format!("</{tag}>");
    let end = text.find(&close)?;
    Some(&text[end + close.len()..])
}

/// What the person typed in a user item, cleared of the context the client
/// attached; empty when the item is all context.
fn typed_words(text: &str) -> &str {
    let mut text = text.trim();
    for header in WRAPPER_HEADERS {
        if let Some(wrapped) = text.strip_prefix(header) {
            return wrapped
                .split_once(REQUEST_HEADER)
                .map_or("", |(_, request)| request.trim());
        }
    }
    if text.starts_with(AGENTS_INSTRUCTIONS_HEADER) {
        return "";
    }
    while let Some(rest) = strip_context_block(text) {
        text = rest.trim_start();
    }
    text.trim_end()
}

/// A user item's typed words, or `None` with the context counted.
fn user_text(text: &str, skipped: &mut HistorySkips) -> Option<String> {
    let typed = typed_words(text);
    if typed.len() != text.trim().len() {
        skipped.injected += 1;
    }
    (!typed.is_empty()).then(|| typed.to_owned())
}

impl Rollout {
    fn read<V: Borrow<Value>>(rows: impl Iterator<Item = (usize, Option<V>)>) -> Self {
        let mut rollout = Self::default();
        let mut first = true;
        for (line, value) in rows {
            let Some(value) = value else {
                rollout.skipped.unreadable += 1;
                continue;
            };
            let value = value.borrow();
            let legacy_meta = first && value.get("type").is_none() && value.get("id").is_some();
            first = false;
            match (str_field(value, "type"), value.get("payload")) {
                (Some(kind), Some(payload)) if payload.is_object() => {
                    let at = time_field(value, "timestamp");
                    rollout.line(kind, payload, line, at);
                }
                _ if legacy_meta => rollout.meta(value, line, None),
                _ if value.get("record_type").is_some() => rollout.skipped.other += 1,
                _ => rollout.response_item(value, line, None),
            }
        }
        rollout
    }

    fn meta(&mut self, payload: &Value, line: usize, at: Option<u64>) {
        self.skipped.other += 1;
        let id = str_field(payload, "id")
            .or_else(|| str_field(payload, "session_id"))
            .map(str::to_owned);
        if let Some(id) = &id {
            self.metas.push((line, id.clone()));
        }
        let ordinal = payload
            .get("subagent_history_start_ordinal")
            .and_then(Value::as_u64)
            .and_then(|line| usize::try_from(line).ok());
        let parent = spawned_by(payload)
            .or_else(|| str_field(payload, "forked_from_id"))
            .map(str::to_owned);
        let resolved = self
            .threads
            .last()
            .is_none_or(|copier| copier.resolved && copier.parent.is_some() && copier.parent == id);
        self.threads.push(Thread {
            line,
            parent,
            spawned: spawned_by(payload).is_some(),
            own_from: ordinal.map(|ordinal| line.saturating_add(ordinal)),
            resolved,
        });
        // A forked or spawned thread's rollout carries its parent's meta again
        // inside the history it copied; the file's own meta comes first.
        if self.session.is_some() {
            return;
        }
        self.session = id;
        let branch = payload.pointer("/git/branch").and_then(Value::as_str);
        self.branch = branch.map(str::to_owned);
        self.spawned_by = spawned_by(payload).map(str::to_owned);
        self.forked_from = str_field(payload, "forked_from_id").map(str::to_owned);
        self.own_history_from = ordinal;
        self.started_at_ms = time_field(payload, "timestamp").or(at);
    }

    fn line(&mut self, kind: &str, payload: &Value, line: usize, at: Option<u64>) {
        match kind {
            "session_meta" => {
                // The file's own meta comes first; a copied history's metas
                // are its parent's.
                if self.session.is_none() {
                    self.cwd = str_field(payload, "cwd").map(str::to_owned);
                }
                self.meta(payload, line, at);
            }
            "response_item" => self.response_item(payload, line, at),
            "event_msg" => self.event(payload, line, at),
            // A turn context states the model of the turns after it; the rest of it is counted, not kept.
            "turn_context" => {
                self.models.extend(str_field(payload, "model").map(|model| (line, model.to_owned())));
                self.skipped.other += 1;
            }
            // Turn context, compaction (its replacement history is a copy),
            // world state, token usage.
            _ => self.skipped.other += 1,
        }
    }

    fn response_item(&mut self, payload: &Value, line: usize, at: Option<u64>) {
        let kind = str_field(payload, "type").unwrap_or_default();
        match kind {
            "message" => {
                let role = match str_field(payload, "role") {
                    Some("user") => HistoryRole::User,
                    Some("assistant") => HistoryRole::Assistant,
                    _ => {
                        self.skipped.system += 1;
                        return;
                    }
                };
                let blocks = content_blocks(payload.get("content"), &mut self.skipped);
                let joined = join_texts(&blocks.iter().map(String::as_str).collect::<Vec<_>>());
                let text = match role {
                    HistoryRole::User => user_text(&joined, &mut self.skipped),
                    HistoryRole::Assistant => Some(joined),
                };
                let Some(text) = text.filter(|text| !text.is_empty()) else {
                    if blocks.iter().all(String::is_empty) {
                        self.skipped.empty += 1;
                    }
                    return;
                };
                self.responses.push(Candidate {
                    line,
                    role,
                    text,
                    blocks,
                    id: str_field(payload, "id").map(str::to_owned),
                    at_ms: at,
                });
            }
            "reasoning" => self.skipped.thinking += 1,
            // Messages between agents, not to or from the person.
            "agent_message" => self.skipped.injected += 1,
            kind if kind.ends_with("_output") => self.skipped.tool_results += 1,
            kind if kind.ends_with("_call") => {
                self.skipped.tool_calls += 1;
                let name = str_field(payload, "name").unwrap_or(kind);
                self.tool_calls.push((line, name.to_owned()));
            }
            _ => self.skipped.other += 1,
        }
    }

    fn event(&mut self, payload: &Value, line: usize, at: Option<u64>) {
        let mut uncounted = HistorySkips::default();
        // An event's item id is a counter within its session (`item-1`,
        // `item-2`, …), reused by every other session, so it never names a
        // message: an event-only message takes a chained id instead.
        let (role, text) = match str_field(payload, "type") {
            Some("user_message") => {
                // Classic events mark instructions and environment as a kind.
                if str_field(payload, "kind").is_some_and(|kind| kind != "plain") {
                    self.skipped.injected += 1;
                    return;
                }
                let text = str_field(payload, "message").unwrap_or_default();
                (HistoryRole::User, text.to_owned())
            }
            Some("agent_message") => {
                let text = str_field(payload, "message").unwrap_or_default().trim();
                (HistoryRole::Assistant, text.to_owned())
            }
            Some("item_completed") => {
                let item = payload.get("item").unwrap_or(&Value::Null);
                let role = match str_field(item, "type") {
                    Some("UserMessage") => HistoryRole::User,
                    Some("AgentMessage") => HistoryRole::Assistant,
                    // Command runs, file changes, tool calls: the event view
                    // of what the response items already count.
                    _ => {
                        self.skipped.other += 1;
                        return;
                    }
                };
                let blocks = content_blocks(item.get("content"), &mut uncounted);
                let text = join_texts(&blocks.iter().map(String::as_str).collect::<Vec<_>>());
                (role, text)
            }
            _ => {
                self.skipped.other += 1;
                return;
            }
        };
        // The event view is cleared of the same context as the item, so the
        // two compare as the same words.
        let text = match role {
            HistoryRole::User => user_text(&text, &mut uncounted),
            HistoryRole::Assistant => Some(text),
        };
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            self.skipped.empty += 1;
            return;
        };
        self.events.push(Candidate {
            line,
            role,
            text,
            blocks: Vec::new(),
            id: None,
            at_ms: at,
        });
    }

    /// Pairs each response item with the events that echo it, then keeps every
    /// message once, in log order.
    fn messages(&mut self) -> Vec<Candidate> {
        let events = std::mem::take(&mut self.events);
        let mut responses = std::mem::take(&mut self.responses);
        let mut by_text: HashMap<(HistoryRole, &str), Vec<usize>> = HashMap::new();
        for (index, event) in events.iter().enumerate() {
            by_text
                .entry((event.role, event.text.as_str()))
                .or_default()
                .push(index);
        }
        // Each item's emission group: the lines after the item before it and
        // before the item after it. Its events are logged there, before the
        // item (a current reply) or after it (a request, a classic reply).
        let groups: Vec<Range<usize>> = (0..responses.len())
            .map(|index| {
                let start = index
                    .checked_sub(1)
                    .map_or(0, |before| responses[before].line + 1);
                let end = responses
                    .get(index + 1)
                    .map_or(usize::MAX, |after| after.line);
                start..end
            })
            .collect();
        // The first event in `group` with these words that no item has claimed.
        let find = |role: HistoryRole, text: &str, group: &Range<usize>, claimed: &[bool]| {
            by_text
                .get(&(role, text))?
                .iter()
                .copied()
                .find(|&index| !claimed[index] && group.contains(&events[index].line))
        };
        let mut claimed = vec![false; events.len()];
        let mut paired = vec![false; responses.len()];
        // Exact twins first, for every item, so no looser match below can take
        // an event that is another item's exact echo.
        for ((response, paired), group) in responses.iter().zip(&mut paired).zip(&groups) {
            if let Some(index) = find(response.role, &response.text, group, &claimed) {
                claimed[index] = true;
                *paired = true;
                self.skipped.duplicates += 1;
            }
        }
        // Classic events echo a reply one content block at a time, after the
        // item; a log read while it is written may hold only the first
        // blocks' events yet. Each block's echo in the item's group is the
        // item's, whether or not every block has one by now.
        for ((response, paired), group) in responses.iter().zip(&mut paired).zip(&groups) {
            if *paired || response.role != HistoryRole::Assistant {
                continue;
            }
            let blocks: Vec<&str> = response
                .blocks
                .iter()
                .map(String::as_str)
                .filter(|block| !block.is_empty())
                .collect();
            if blocks.len() < 2 {
                continue;
            }
            for block in blocks {
                if let Some(index) = find(response.role, block, group, &claimed) {
                    claimed[index] = true;
                    *paired = true;
                    self.skipped.duplicates += 1;
                }
            }
        }
        // A user item that still wraps its event's words in context no rule
        // knows: the event logged right after it, in its group.
        for ((response, paired), group) in responses.iter_mut().zip(&mut paired).zip(&groups) {
            if *paired || response.role != HistoryRole::User {
                continue;
            }
            let wrapped = events.iter().enumerate().find(|(index, event)| {
                !claimed[*index]
                    && event.role == HistoryRole::User
                    && event.line > response.line
                    && group.contains(&event.line)
                    && event.line - response.line <= WRAPPED_PAIR_WINDOW
                    && response.text.contains(event.text.as_str())
            });
            if let Some((index, event)) = wrapped {
                claimed[index] = true;
                *paired = true;
                self.skipped.duplicates += 1;
                response.text.clone_from(&event.text);
            }
        }
        let mut kept = responses;
        kept.extend(
            events
                .into_iter()
                .zip(claimed)
                .filter_map(|(event, claimed)| (!claimed).then_some(event)),
        );
        kept.sort_by_key(|candidate| candidate.line);
        kept
    }

    fn conversation(&mut self, file: &HistoryFile) -> Kept {
        let session = self.session.clone().unwrap_or_else(|| file.stem.clone());
        let parent = self.spawned_by.clone().or_else(|| self.forked_from.clone());
        let kind = if parent.is_some() {
            HistoryThreadKind::Subagent
        } else {
            HistoryThreadKind::Main
        };
        let messages = self.messages();
        let mut conversation = HistoryConversation::new(session.clone(), kind, parent);
        conversation.started_at_ms = self.started_at_ms;
        let mut lines = Vec::with_capacity(messages.len());
        let mut tool_calls = std::mem::take(&mut self.tool_calls).into_iter().peekable();
        let mut pending: Vec<String> = Vec::new();
        // An id-less message chains from the session its history began in:
        // the last meta before the first message, which a copied history
        // carries.
        let first_line = messages.first().map_or(0, |candidate| candidate.line);
        let mut previous = self
            .metas
            .iter()
            .rev()
            .find(|(line, _)| *line < first_line)
            .map_or_else(|| session.clone(), |(_, id)| id.clone());
        let mut own_chain = false;
        let (mut models, mut model) = (self.models.iter().peekable(), None::<&String>);
        for candidate in messages {
            // A thread's own messages chain from its own session, so the same
            // words typed after the same copied history in two forks stay two
            // messages; only the copied history chains from the parent's.
            if !own_chain
                && self
                    .own_history_from
                    .is_some_and(|start| candidate.line >= start)
            {
                own_chain = true;
                previous.clone_from(&session);
            }
            // Calls logged before this message label the assistant message
            // they followed, or else this one.
            while let Some((_, name)) = tool_calls.next_if(|(call, _)| *call < candidate.line) {
                match conversation.messages.last_mut() {
                    Some(last) if last.role == HistoryRole::Assistant => last.tools.push(name),
                    _ => pending.push(name),
                }
            }
            let line = candidate.line;
            let chained = chained_id(candidate.role, &previous);
            let (native_id, alias) = match candidate.id {
                Some(id) => (id, Some(chained)),
                None => (chained, None),
            };
            previous.clone_from(&native_id);
            let mut message = HistoryMessage {
                native_id,
                parent_id: None,
                role: candidate.role,
                text: candidate.text,
                at_ms: candidate.at_ms,
                said_by: None,
                tools: Vec::new(),
                alias,
                model: None,
            };
            // The model of a reply is the one the latest turn context before it states, found by a cursor walked
            // once with the messages, as the tool calls are.
            while let Some((_, stated)) = models.next_if(|(at, _)| *at < line) {
                model = Some(stated);
            }
            if message.role == HistoryRole::Assistant {
                message.model = model.cloned();
            }
            match message.role {
                HistoryRole::Assistant => message.tools = std::mem::take(&mut pending),
                HistoryRole::User => {
                    pending.clear();
                    message.said_by = said_by(&self.threads, line).map(str::to_owned);
                }
            }
            conversation.messages.push(message);
            lines.push((line, line));
        }
        if let Some(last) = conversation
            .messages
            .last_mut()
            .filter(|last| last.role == HistoryRole::Assistant)
        {
            last.tools.extend(tool_calls.map(|(_, name)| name));
        }
        conversation.skipped = self.skipped;
        conversation.own_started_at_ms = self.started_at_ms;
        conversation.cwd = self.cwd.take();
        Kept { conversation, lines }
    }
}

/// The events that say a thought: a section of its summary, or its full text.
const THOUGHTS: [&str; 2] = ["agent_reasoning", "agent_reasoning_raw_content"];

/// The events that say what a call gave back. The rollout logs them beside the
/// output item of the same `call_id`, or alone when the item was never written.
const RETURNS: [&str; 4] = [
    "exec_command_end",
    "mcp_tool_call_end",
    "patch_apply_end",
    "dynamic_tool_call_response",
];

/// The rollout's rows whole, in its order: every response item, and an event
/// where no item says the same. Session metas, turn contexts, token counts and
/// compactions are no messages; the model, folder, branch and counts they state
/// are on the messages they are of.
pub(super) fn whole(mut rows: Vec<Row<'_>>, file: &HistoryFile) -> Log {
    let mut rollout = Rollout::read(rows.iter().map(Row::record));
    let (threads, mut said) = agent::said(vec![rollout.conversation(file)]);
    // Ids begin where the words' ids do: in the session the history began in.
    let first = said.keys().next().copied().unwrap_or(usize::MAX);
    let mut metas = rollout.metas.iter().rev();
    let began = metas.find(|(line, _)| *line < first).map(|(_, id)| id.clone());
    let session = threads[0].native_id.clone();
    let mut view = View {
        places: Places::of(began.unwrap_or_else(|| session.clone())),
        session: Some(session),
        rollout,
        twins: twins(&mut rows),
        model: None,
        messages: Vec::new(),
    };
    for row in rows {
        let said = said.remove(&row.line);
        view.row(row, said);
    }
    Log { threads, messages: view.messages }
}

/// Events by the call they are of, each under its own type.
type Twins = HashMap<String, Vec<(String, Fields)>>;

fn is_event(row: &Row<'_>) -> bool {
    str_field(&row.value, "type") == Some("event_msg")
}

/// Moves the events that repeat an item out of the rows. Those of a call whose
/// output item the rollout holds are given back, to go on that item. A thought's
/// say what its item says, and are logged right before or after it.
fn twins(rows: &mut [Row<'_>]) -> Twins {
    // Both items bordering an event group must see the whole group before any echo is removed.
    let mut echoes = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let texts = thought_texts(row);
        if texts.is_empty() {
            continue;
        }
        let repeats = |row: &Row<'_>| {
            let event = &row.value["payload"];
            str_field(event, "type").is_some_and(|kind| THOUGHTS.contains(&kind))
                && str_field(event, "text").is_some_and(|text| texts.contains(text.trim()))
        };
        let before = (0..at).rev().take_while(|&i| is_event(&rows[i]));
        let after = (at + 1..rows.len()).take_while(|&i| is_event(&rows[i]));
        echoes.extend(before.chain(after).filter(|&i| repeats(&rows[i])));
    }
    for i in echoes {
        rows[i].value.take();
    }
    let answers = |row: &Row<'_>| {
        let item = record(row);
        let output = !is_event(row) && str_field(item, "type")?.ends_with("_output");
        output.then(|| str_field(item, "call_id").map(str::to_owned))?
    };
    let answered: HashSet<String> = rows.iter().filter_map(answers).collect();
    let mut twins = Twins::new();
    for row in rows.iter_mut().filter(|row| is_event(row)) {
        let call = str_field(&row.value["payload"], "call_id").map(str::to_owned);
        let Some(call) = call.filter(|call| answered.contains(call)) else {
            continue;
        };
        let mut event = agent::inner(&mut row.fields(), "payload");
        event.remove("call_id");
        let kind = agent::taken(&mut event, "type").unwrap_or_default();
        twins.entry(call).or_default().push((kind, event));
    }
    twins
}

/// The record a row wraps, or, in an older rollout, the bare one it is.
fn record<'a>(row: &'a Row<'_>) -> &'a Value {
    row.value.get("payload").unwrap_or(&row.value)
}

/// The texts of a row that is a reasoning item; none for any other.
fn thought_texts(row: &Row<'_>) -> HashSet<String> {
    let item = Some(record(row)).filter(|item| str_field(item, "type") == Some("reasoning"));
    let blocks = |item: &Value| {
        let lists = ["summary", "content"].into_iter().filter_map(|name| item.get(name));
        let blocks = lists.filter_map(Value::as_array).flatten();
        let texts = blocks.filter_map(|block| str_field(block, "text"));
        texts.map(|text| text.trim().to_owned()).collect()
    };
    item.filter(|_| !is_event(row)).map(blocks).unwrap_or_default()
}

/// The rows of a rollout, being read into messages.
struct View {
    rollout: Rollout,
    places: Places,
    /// The rollout's session, until its own history starts: what comes before
    /// is a copy of its parent's, ids and all.
    session: Option<String>,
    twins: Twins,
    /// The model the latest turn context states.
    model: Option<String>,
    messages: Vec<Message>,
}

/// What a message is known by when the rollout gives it no id.
enum Known {
    /// The call it makes or answers.
    Call(String),
    /// What it is, after the last spoken message.
    Place(String),
}

impl View {
    fn row(&mut self, mut row: Row<'_>, said: Option<Said>) {
        let at_ms = time_field(&row.value, "timestamp");
        let wrapper = str_field(&row.value, "type").map(str::to_owned);
        let wrapped = row.value.get("payload").is_some_and(Value::is_object);
        let mut fields = row.fields();
        let (wrapper, path, mut item) = match wrapper {
            Some(wrapper) if wrapped => (wrapper, "/payload", agent::inner(&mut fields, "payload")),
            _ => ("response_item".to_owned(), "", std::mem::take(&mut fields)),
        };
        if self.rollout.own_history_from.is_some_and(|start| row.line >= start)
            && let Some(session) = self.session.take()
        {
            self.places.begin(session);
        }
        let branch = self.rollout.branch.clone();
        let mut message = Message { at_ms, branch, ..Message::default() };
        let stated = |name| item.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
        let (kind, id) = (stated("type"), stated("id"));
        let known = match wrapper.as_str() {
            "response_item" => self.item(&kind, &mut item, (row.raw, path), &mut message),
            "event_msg" => self.event(&kind, &mut item, said.as_ref(), &mut message),
            "turn_context" => {
                self.model = agent::taken(&mut item, "model").or(self.model.take());
                None
            }
            _ => None,
        };
        let Some(known) = known else {
            return;
        };
        if message.role == "assistant" {
            message.model.clone_from(&self.model);
        }
        if let Some(said) = said {
            self.places.follow(&said.message);
            message.say(said.message);
        } else {
            message.id = match known {
                Known::Call(name) => self.places.of_call(&name),
                Known::Place(name) => self.places.id(&name),
            };
            // An event's own id only counts within its session. An item's is the message's, and
            // the other is the one it had while its event stood alone.
            if wrapper == "response_item" && !id.is_empty() {
                message.aliases.push(std::mem::replace(&mut message.id, id));
            }
            if message.speaker.is_none() {
                message.leave(false, said_by(&self.rollout.threads, row.line));
            }
        }
        if path.is_empty() {
            fields = item;
        } else {
            agent::put_back(&mut fields, "payload", item);
        }
        message.stated.extend(fields);
        self.messages.push(message);
    }

    /// Reads a response item: what went to the model or came from it.
    fn item(
        &mut self,
        kind: &str,
        item: &mut Fields,
        (raw, path): (&str, &str),
        message: &mut Message,
    ) -> Option<Known> {
        let (role, parts, known) = match kind {
            "" => return None,
            "message" | "agent_message" => {
                let content = item.remove("content").unwrap_or_default();
                let parts = agent::parts(content, raw, &format!("{path}/content"), None);
                // Between agents: the one that wrote it speaks, never the person.
                if kind == "agent_message" {
                    let author = item.get("author").and_then(Value::as_str);
                    message.speaker = Some(author.unwrap_or(UNKNOWN_SPEAKER).to_owned());
                }
                let role = agent::taken(item, "role");
                let side = if kind == "message" { "system" } else { "user" };
                let role = role.unwrap_or_else(|| side.to_owned());
                (role.clone(), parts, Known::Place(role))
            }
            "reasoning" => ("assistant".to_owned(), thoughts(item), Known::Place(kind.to_owned())),
            kind if kind.ends_with("_output") => {
                let (part, call) = self.returned(item, message);
                let call = call.unwrap_or_else(|| kind.to_owned());
                ("tool".to_owned(), vec![part], Known::Call(format!("{call}/output")))
            }
            kind if kind.ends_with("_call") => {
                let (part, reparsed) = called(kind, item, raw, path);
                let known = match part["id"].as_str() {
                    Some(call) => Known::Call(call.to_owned()),
                    None => Known::Place(kind.to_owned()),
                };
                if reparsed {
                    message.reparsed_paths.push("/parts/0/input".to_owned());
                }
                ("assistant".to_owned(), vec![part], known)
            }
            // An item no rule knows went to the model or came from it all the same.
            _ => {
                let part = agent::other(std::mem::take(item));
                ("system".to_owned(), vec![part], Known::Place(kind.to_owned()))
            }
        };
        (message.role, message.parts) = (role, parts);
        Some(known)
    }

    /// An output item, with what the events of its call say of it: whether it
    /// failed, where the item does not, and the rest under their own types.
    fn returned(&mut self, item: &mut Fields, message: &mut Message) -> (Value, Option<String>) {
        let call = agent::taken(item, "call_id");
        // A search of the tools states its answer in fields of its own.
        let output = item.remove("output").unwrap_or_else(|| Value::Object(all_but_type(item)));
        let mut is_error = failed(item).or_else(|| failed(output.as_object()?));
        let twins = call.as_ref().and_then(|call| self.twins.remove(call));
        for (kind, event) in twins.into_iter().flatten() {
            is_error = is_error.or_else(|| failed(&event));
            message.stated.insert(kind, Value::Object(event));
        }
        let id = call.clone().map(Value::String);
        (agent::returned(id, output, is_error, Fields::new()), call)
    }

    /// Reads an event: a message whose item is not logged (yet), or a thought
    /// or a return that no item holds. The counts of a reply go on it.
    fn event(
        &mut self,
        kind: &str,
        event: &mut Fields,
        said: Option<&Said>,
        message: &mut Message,
    ) -> Option<Known> {
        if let Some(said) = said {
            message.role = match said.message.role {
                HistoryRole::User => "user".to_owned(),
                HistoryRole::Assistant => "assistant".to_owned(),
            };
            message.parts = shown(event);
            return Some(Known::Place(message.role.clone()));
        }
        match kind {
            kind if THOUGHTS.contains(&kind) => {
                let text = agent::taken(event, "text")?;
                let part = agent::reasoning(json!(text), Fields::new());
                // The sections of one thought come one event each; its item will hold them all.
                let goes_on = |last: &&mut Message| {
                    last.stated.get("payload").is_some_and(|payload| payload["type"] == kind)
                };
                if let Some(last) = self.messages.last_mut().filter(goes_on) {
                    last.parts.push(part);
                    return None;
                }
                (message.role, message.parts) = ("assistant".to_owned(), vec![part]);
                Some(Known::Place("reasoning".to_owned()))
            }
            kind if RETURNS.contains(&kind) => {
                let id = event.remove("call_id");
                let call = id.as_ref().and_then(Value::as_str).unwrap_or(kind);
                let known = Known::Call(format!("{call}/output"));
                let output = all_but_type(event);
                let is_error = failed(&output);
                let part = agent::returned(id, Value::Object(output), is_error, Fields::new());
                (message.role, message.parts) = ("tool".to_owned(), vec![part]);
                Some(known)
            }
            "token_count" => {
                let counts = event.remove("info").filter(|counts| !counts.is_null())?;
                let reply = self.messages.iter_mut().rfind(|message| message.role == "assistant")?;
                reply.stated.insert("token_count".to_owned(), counts);
                None
            }
            _ => None,
        }
    }
}

/// A reasoning item's parts: its summary's sections, then its full text, each
/// with the type that tells which it is. What the item holds sealed stands on
/// the first of them, or alone on one without a text.
fn thoughts(item: &mut Fields) -> Vec<Value> {
    let mut parts = Vec::new();
    for name in ["summary", "content"] {
        let blocks = match item.remove(name) {
            Some(Value::Array(blocks)) => blocks,
            stated => stated.filter(|stated| !stated.is_null()).into_iter().collect(),
        };
        parts.extend(blocks.into_iter().map(|block| match block {
            Value::Object(mut block) => {
                let text = block.remove("text").unwrap_or_default();
                agent::reasoning(text, block)
            }
            text => agent::reasoning(text, Fields::new()),
        }));
    }
    if let Some(sealed) = item.remove("encrypted_content").filter(|sealed| !sealed.is_null()) {
        if parts.is_empty() {
            parts.push(agent::reasoning(Value::Null, Fields::new()));
        }
        parts[0]["encrypted_content"] = sealed;
    }
    parts
}

/// A call item's part. A function's arguments are JSON in a text, and its input
/// is what they say; a text that is no JSON, like a custom tool's input, is the
/// input as it stands.
fn called(kind: &str, item: &mut Fields, raw: &str, path: &str) -> (Value, bool) {
    let id = item.remove("call_id").filter(|id| !id.is_null());
    let id = id.or_else(|| item.get("id").cloned());
    let name = item.remove("name").unwrap_or_else(|| json!(kind));
    let names = ["arguments", "input", "action"];
    let field = names.into_iter().find(|name| item.contains_key(*name)).unwrap_or("input");
    let stated = item.remove(field).unwrap_or_default();
    if let (Value::String(text), "arguments") = (&stated, field)
        && let Ok(input) = serde_json::from_str(text)
    {
        return (agent::call(id, name, input, Some(text), Fields::new()), true);
    }
    let spelled = agent::spelled(raw, &format!("{path}/{field}"));
    (agent::call(id, name, stated, spelled, Fields::new()), false)
}

/// The parts of a message only an event holds: the blocks of a completed item,
/// or the text and the pictures of a classic one.
fn shown(event: &mut Fields) -> Vec<Value> {
    let mut item = agent::inner(event, "item");
    if let Some(content) = item.remove("content") {
        agent::put_back(event, "item", item);
        return agent::parts(content, "", "", None);
    }
    agent::put_back(event, "item", item);
    let mut parts = agent::texts(agent::taken(event, "message"));
    for (name, field) in [("images", "image_url"), ("local_images", "path")] {
        let Some(Value::Array(images)) = event.remove(name) else {
            continue;
        };
        let image = |image| agent::image(Fields::from_iter([(field.to_owned(), image)]));
        parts.extend(images.into_iter().map(image));
    }
    parts
}

/// What a record states, moved out of it; its type alone stays.
fn all_but_type(record: &mut Fields) -> Fields {
    let kind = record.remove("type");
    let stated = std::mem::take(record);
    record.extend(kind.map(|kind| ("type".to_owned(), kind)));
    stated
}

/// Whether what a call gave back says that it failed, in one of the ways the
/// rollout's records say it; `None` where it does not say.
fn failed(stated: &Fields) -> Option<bool> {
    let flag = |name: &str| stated.get(name).and_then(Value::as_bool);
    let result = |name: &str| stated.get("result").and_then(|result| result.get(name));
    let exit = stated.get("exit_code").and_then(Value::as_i64);
    flag("success")
        .map(|done| !done)
        .or(exit.map(|code| code != 0))
        .or(flag("is_error").or(flag("isError")))
        .or(result("Err").map(|_| true))
        .or(result("Ok").map(|ok| ok.as_object().and_then(failed).unwrap_or(false)))
}

/// An id for a message the rollout recorded without one: its side and the id
/// of the message before it (for the first, of the session its history began
/// in). A copied history reproduces both; another session does not.
pub(super) fn chained_id(role: HistoryRole, previous: &str) -> String {
    // The core's plain BLAKE3 of the same bytes the old streaming hasher read: the ids stay the old ones.
    let side: &[u8] = match role {
        HistoryRole::User => b"user\0",
        HistoryRole::Assistant => b"asst\0",
    };
    let hash = core_pack_api::base::fingerprint::file_hash(&[side, previous.as_bytes()].concat());
    let hex: String = hash[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("chained:{hex}")
}
