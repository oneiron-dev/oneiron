// PORTED FROM crates/oneiron/src/ingest/history/claude_code.rs @ fc850abbb26
//! Claude Code session logs: one JSONL file per session in a project
//! directory, and one per subagent under `<session>/subagents/`.
//!
//! A log interleaves the conversation with bookkeeping. An assistant reply
//! arrives as one line per content block (text, tool call, thinking), each with
//! its own `uuid`. Tool results come back as user lines. The host also writes
//! user-side lines nobody typed: reminders, task notifications, slash-command
//! wrappers, compaction summaries. Only what a person or the assistant said is
//! kept; the rest is counted. [`whole`] keeps the rest too, each row a message
//! of its own.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::Value;

use super::agent::{self, Fields, Kept, Log, Message, Row};
use super::text::{join_texts, records, str_field, time_field};
use super::{
    DELEGATING_AGENT, HistoryConversation, HistoryFile, HistoryMessage, HistoryRole, HistorySkips,
    HistoryThreadKind,
};

/// User-side text the host wrote rather than the person: command wrappers and
/// their output, shell escapes, notifications, interruption markers.
pub const INJECTED_PREFIXES: [&str; 8] = [
    "<command-",
    "<local-command-",
    "<bash-",
    "<task-notification",
    "<system-reminder",
    "<user-prompt-submit-hook",
    "[Request interrupted by user",
    "Caveat: The messages below",
];

/// One conversation being assembled, with the tool names waiting for the next
/// assistant message and the best title seen so far.
struct Thread {
    conversation: HistoryConversation,
    pending_tools: Vec<String>,
    title_rank: u8,
    /// The line being read, and those of each message kept: where it stands
    /// and where its words are.
    line: usize,
    lines: Vec<(usize, usize)>,
    queued: VecDeque<Queued>,
    said: Vec<SaidLine>,
    /// The queued prompt's id, for each of `said` a hand-over took as its copy.
    copied: Vec<Option<String>>,
}

impl Thread {
    fn new(conversation: HistoryConversation) -> Self {
        Self::with_said(conversation, Vec::new())
    }

    fn with_said(conversation: HistoryConversation, said: Vec<SaidLine>) -> Self {
        let copied = vec![None; said.len()];
        Self {
            conversation,
            pending_tools: Vec::new(),
            title_rank: 0,
            line: 0,
            lines: Vec::new(),
            queued: VecDeque::new(),
            said,
            copied,
        }
    }

    fn kept(mut self) -> Kept {
        // A read of the log between a hand-over and its copy landed the prompt
        // from the queue; the copy is known by that identity too.
        for (said, queue_id) in self.said.iter().zip(self.copied) {
            if let Some(queue_id) = queue_id
                && let Some(copy) = self
                    .conversation
                    .messages
                    .iter_mut()
                    .find(|message| message.native_id == said.native_id)
            {
                copy.alias = Some(queue_id);
            }
        }
        Kept {
            conversation: self.conversation,
            lines: self.lines,
        }
    }

    fn skipped(&mut self) -> &mut HistorySkips {
        &mut self.conversation.skipped
    }

    fn push(&mut self, mut message: HistoryMessage) {
        if message.role == HistoryRole::Assistant {
            let mut tools = std::mem::take(&mut self.pending_tools);
            tools.append(&mut message.tools);
            message.tools = tools;
        } else {
            self.pending_tools.clear();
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

    fn title(&mut self, title: Option<&str>, rank: u8) {
        if let Some(title) = title
            && rank >= self.title_rank
        {
            self.conversation.title = Some(title.to_owned());
            self.title_rank = rank;
        }
    }
}

pub(super) fn decode(text: &str, file: &HistoryFile, record_bytes: usize) -> Vec<HistoryConversation> {
    let threads = read(records(text, record_bytes), file);
    threads.into_iter().map(|kept| kept.conversation).collect()
}

/// What the log's records say: its own thread first, then each inline
/// sidechain's.
fn read<V: Borrow<Value>>(
    rows: impl Iterator<Item = (usize, Option<V>)> + Clone,
    file: &HistoryFile,
) -> Vec<Kept> {
    // Subagent logs sit under `<session>/subagents/`, or (older releases) as
    // `agent-<id>.jsonl` beside the sessions, naming their session in each line.
    let session = file.parent.clone().or_else(|| {
        file.stem
            .starts_with("agent-")
            .then(|| first_session_id(rows.clone()))
            .flatten()
    });
    let (id, kind, parent) = match session {
        Some(session) => (
            format!("{session}/{}", file.stem),
            HistoryThreadKind::Subagent,
            Some(session),
        ),
        None => (file.stem.clone(), HistoryThreadKind::Main, None),
    };
    let said_by = (kind == HistoryThreadKind::Subagent).then_some(DELEGATING_AGENT);
    let mut said_by_thread = said_lines(rows.clone(), kind, &id);
    let mut main = Thread::with_said(
        HistoryConversation::new(id.clone(), kind, parent),
        said_by_thread.remove(&None).unwrap_or_default(),
    );
    // Older logs keep a session's sidechains inline; each agent gets its own
    // conversation, in the order it first appears.
    let mut sidechains: Vec<(String, Thread)> = Vec::new();

    for (line, value) in rows {
        let Some(value) = value else {
            main.skipped().unreadable += 1;
            continue;
        };
        let value = value.borrow();
        let (thread, said_by) = if let Some(agent) = sidechain(kind, value) {
            let position = match sidechains.iter().position(|(key, _)| key == agent) {
                Some(position) => position,
                None => {
                    let conversation = HistoryConversation::new(
                        sidechain_id(&id, agent),
                        HistoryThreadKind::Sidechain,
                        Some(id.clone()),
                    );
                    let said = said_by_thread
                        .remove(&Some(agent.to_owned()))
                        .unwrap_or_default();
                    sidechains.push((agent.to_owned(), Thread::with_said(conversation, said)));
                    sidechains.len() - 1
                }
            };
            (&mut sidechains[position].1, Some(DELEGATING_AGENT))
        } else {
            (&mut main, said_by)
        };
        thread.line = line;
        // Every line names the folder Claude Code ran in; the first is where
        // the session started.
        if thread.conversation.cwd.is_none() {
            thread.conversation.cwd = str_field(value, "cwd").map(str::to_owned);
        }
        let fallback_id = line_id(&id, line);
        match str_field(value, "type") {
            Some("user") => user_line(thread, value, &fallback_id, said_by),
            Some("assistant") => assistant_line(thread, value, &fallback_id),
            Some("attachment") => attachment_line(thread, value, &fallback_id, said_by),
            Some("queue-operation") => thread.queue_line(value, line, &fallback_id, said_by),
            Some("system") => thread.skipped().system += 1,
            Some("custom-title") => {
                thread.title(str_field(value, "customTitle"), 3);
                thread.skipped().other += 1;
            }
            Some("ai-title") => {
                thread.title(str_field(value, "aiTitle"), 2);
                thread.skipped().other += 1;
            }
            Some("summary") => {
                thread.title(str_field(value, "summary"), 1);
                thread.skipped().other += 1;
            }
            _ => thread.skipped().other += 1,
        }
    }
    let mut out = vec![main.kept()];
    out.extend(sidechains.into_iter().map(|(_, thread)| thread.kept()));
    out
}

/// The agent whose inline sidechain a line is; `None` for the log's own
/// thread. A subagent's own log is all sidechain; only a session's log keeps
/// sidechains inline.
fn sidechain(kind: HistoryThreadKind, value: &Value) -> Option<&str> {
    let inline = kind == HistoryThreadKind::Main
        && value.get("isSidechain").and_then(Value::as_bool) == Some(true);
    inline.then(|| str_field(value, "agentId").unwrap_or("sidechain"))
}

fn sidechain_id(id: &str, agent: &str) -> String {
    format!("{id}/sidechain/{agent}")
}

/// The id of a line that carries none, in the log `id`.
fn line_id(id: &str, line: usize) -> String {
    format!("{id}#L{line}")
}

/// A prompt typed while the assistant was busy, waiting in Claude Code's queue.
struct Queued {
    text: String,
    at_ms: Option<u64>,
    native_id: String,
    /// The line that queued it.
    line: usize,
}

/// A message the log keeps on a line of its own, as the reader keeps it.
struct SaidLine {
    line: usize,
    role: HistoryRole,
    text: String,
    native_id: String,
}

/// Every message each thread keeps on a line of its own (typed lines, queued
/// command attachments, replies), keyed by `None` for the log's own thread and
/// `Some(agent)` for each inline sidechain, so each thread's queued prompts
/// match only copies on that same thread.
fn said_lines<V: Borrow<Value>>(
    rows: impl Iterator<Item = (usize, Option<V>)>,
    kind: HistoryThreadKind,
    id: &str,
) -> BTreeMap<Option<String>, Vec<SaidLine>> {
    let mut by_thread: BTreeMap<Option<String>, Vec<SaidLine>> = BTreeMap::new();
    for (line, value) in rows {
        let Some(value) = value else {
            continue;
        };
        let value = value.borrow();
        let owner = sidechain(kind, value).map(str::to_owned);
        let mut scratch = Thread::new(HistoryConversation::new(
            String::new(),
            HistoryThreadKind::Main,
            None,
        ));
        let fallback_id = line_id(id, line);
        match str_field(value, "type") {
            Some("user") => user_line(&mut scratch, value, &fallback_id, None),
            Some("assistant") => assistant_line(&mut scratch, value, &fallback_id),
            Some("attachment") => attachment_line(&mut scratch, value, &fallback_id, None),
            _ => {}
        }
        by_thread
            .entry(owner)
            .or_default()
            .extend(
                scratch
                    .conversation
                    .messages
                    .into_iter()
                    .map(|message| SaidLine {
                        line,
                        role: message.role,
                        text: message.text,
                        native_id: message.native_id,
                    }),
            );
    }
    by_thread
}

impl Thread {
    /// Claude Code's prompt queue, scoped to this thread: `enqueue` holds the
    /// words; `dequeue` hands the oldest to the next turn and `remove` hands
    /// one over mid-turn. Either may leave no other trace of the words (a meta
    /// wrapper, an attachment the log did not keep), so a handed-over prompt
    /// lands from here unless this thread holds its own copy: a kept typed line
    /// or queued-command attachment with its words, after it was queued and
    /// before the reply that follows the hand-over, that no other hand-over
    /// took. The copy keeps the queued prompt's id as its alias. The same words
    /// asked at another time stay their own message. `popAll` takes the queue
    /// back into the input box: those prompts were withdrawn.
    fn queue_line(
        &mut self,
        value: &Value,
        line: usize,
        fallback_id: &str,
        said_by: Option<&'static str>,
    ) {
        let content = str_field(value, "content").map(str::trim);
        let handed = match str_field(value, "operation") {
            Some("enqueue") => {
                match content {
                    Some(text) if !text.starts_with('<') && !is_injected(text) => {
                        self.conversation.skipped.other += 1;
                        self.queued.push_back(Queued {
                            text: text.to_owned(),
                            at_ms: time_field(value, "timestamp"),
                            native_id: fallback_id.to_owned(),
                            line,
                        });
                    }
                    _ => self.conversation.skipped.injected += 1,
                }
                None
            }
            Some("dequeue") => {
                self.conversation.skipped.other += 1;
                self.queued.pop_front()
            }
            Some("remove") => {
                self.conversation.skipped.other += 1;
                content.and_then(|text| {
                    let position = self.queued.iter().position(|queued| queued.text == text)?;
                    self.queued.remove(position)
                })
            }
            Some("popAll") => {
                self.conversation.skipped.other += 1;
                self.queued.clear();
                None
            }
            _ => {
                self.conversation.skipped.other += 1;
                None
            }
        };
        let Some(queued) = handed else {
            return;
        };
        let answered = self
            .said
            .iter()
            .find(|said| said.line > line && said.role == HistoryRole::Assistant)
            .map_or(usize::MAX, |reply| reply.line);
        let copy = self
            .said
            .iter()
            .zip(self.copied.iter())
            .position(|(said, copied)| {
                copied.is_none()
                    && said.role == HistoryRole::User
                    && said.line > queued.line
                    && said.line < answered
                    && said.text == queued.text
            });
        if let Some(copy) = copy {
            self.copied[copy] = Some(queued.native_id);
            self.conversation.skipped.duplicates += 1;
            return;
        }
        self.push(HistoryMessage {
            native_id: queued.native_id,
            parent_id: None,
            role: HistoryRole::User,
            text: queued.text,
            at_ms: queued.at_ms,
            said_by: said_by.map(str::to_owned),
            tools: Vec::new(),
            alias: None,
            model: None,
        });
        // It stands where it was handed over; its words are where it was queued.
        if let Some((_, words)) = self.lines.last_mut() {
            *words = queued.line;
        }
    }
}

/// The session id the first line that names one carries.
fn first_session_id<V: Borrow<Value>>(
    mut rows: impl Iterator<Item = (usize, Option<V>)>,
) -> Option<String> {
    rows.find_map(|(_, value)| str_field(value?.borrow(), "sessionId").map(str::to_owned))
}

/// Claude Code's command wrapper (`<command-name>NAME</command-name>`, and
/// `<command-args>ARGS</command-args>` when given), parsed into `(name, args)`.
/// Closed list: only text starting with `<command-` is unwrapped; any other
/// harness-injected row (such as a task notification mentioning `<command-name>`)
/// returns `None`.
pub fn wrapped_command(text: &str) -> Option<(&str, Option<&str>)> {
    if !text.trim_start().starts_with("<command-") {
        return None;
    }
    let field = |tag: &str| {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let start = text.find(&open)? + open.len();
        let end = start + text[start..].find(&close)?;
        Some(text[start..end].trim())
    };
    let name = field("command-name").filter(|name| !name.is_empty())?;
    let arguments = field("command-args").filter(|arguments| !arguments.is_empty());
    Some((name, arguments))
}

/// What the person typed for a Claude Code command wrapper: `NAME`, or
/// `NAME ARGS` with one space when `<command-args>` is non-empty.
pub fn unwrapped_command(text: &str) -> Option<String> {
    let (name, arguments) = wrapped_command(text)?;
    Some(match arguments {
        Some(arguments) => format!("{name} {arguments}"),
        None => name.to_owned(),
    })
}

/// A slash command the person typed with arguments, as they typed it. Without
/// arguments (`/cost`, `/clear`) it is a command, not words.
fn typed_command(text: &str) -> Option<String> {
    let (name, arguments) = wrapped_command(text)?;
    let arguments = arguments?;
    Some(format!("{name} {arguments}"))
}

fn message(value: &Value, fallback_id: &str, role: HistoryRole, text: String) -> HistoryMessage {
    HistoryMessage {
        native_id: str_field(value, "uuid").unwrap_or(fallback_id).to_owned(),
        parent_id: str_field(value, "parentUuid").map(str::to_owned),
        role,
        text,
        at_ms: time_field(value, "timestamp"),
        said_by: None,
        tools: Vec::new(),
        alias: None,
        model: (role == HistoryRole::Assistant).then(|| value.pointer("/message/model").and_then(Value::as_str).map(str::to_owned)).flatten(),
    }
}

/// Whether `text` begins with one of Claude Code's host-injected prefixes.
pub fn is_injected(text: &str) -> bool {
    let text = text.trim_start();
    INJECTED_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
}

/// User-side text of a Claude Code log row as typed by the person: unwraps
/// Claude Code's command wrapper (`<command-name>` + optional `<command-args>`),
/// returns `None` for any other host-injected row (`INJECTED_PREFIXES`), and
/// leaves every other text (including unrecognized wrappers) verbatim.
pub fn user_ask_text(text: &str) -> Option<String> {
    if is_injected(text) {
        unwrapped_command(text)
    } else {
        Some(text.to_owned())
    }
}

/// A user-side origin other than a person typing: a task notification, a
/// peer agent, a coordinator.
fn foreign_origin(origin: Option<&Value>) -> bool {
    origin.is_some_and(|origin| str_field(origin, "kind") != Some("human"))
}

/// Text blocks of a content value; tool results and attachments are counted.
fn user_text(content: Option<&Value>, skipped: &mut HistorySkips) -> String {
    match content {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Array(blocks)) => {
            let mut texts = Vec::new();
            for block in blocks {
                match str_field(block, "type") {
                    Some("text") => texts.extend(str_field(block, "text")),
                    Some("tool_result") => skipped.tool_results += 1,
                    Some("image" | "document") => skipped.attachments += 1,
                    _ => skipped.other += 1,
                }
            }
            join_texts(&texts)
        }
        _ => String::new(),
    }
}

/// Whether a JSON object of a user line says of itself that the person did not
/// type it (`isMeta`, `isCompactSummary`, `isVisibleInTranscriptOnly`, or a
/// non-human `origin`).
pub fn host_wrote_user_map(entry: &serde_json::Map<String, Value>) -> bool {
    let flagged = ["isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"]
        .iter()
        .any(|flag| entry.get(*flag).and_then(Value::as_bool) == Some(true));
    flagged || foreign_origin(entry.get("origin"))
}

/// Whether a user line says of itself that the person did not type it.
pub fn host_wrote_user_row(value: &Value) -> bool {
    value.as_object().is_some_and(host_wrote_user_map)
}

fn user_line(thread: &mut Thread, value: &Value, fallback_id: &str, said_by: Option<&'static str>) {
    if host_wrote_user_row(value) {
        thread.skipped().injected += 1;
        return;
    }
    let content = value.pointer("/message/content");
    let carried_result = content.and_then(Value::as_array).is_some_and(|blocks| {
        blocks
            .iter()
            .any(|block| str_field(block, "type") == Some("tool_result"))
    });
    let text = user_text(content, thread.skipped());
    if text.is_empty() {
        if !carried_result {
            thread.skipped().empty += 1;
        }
        return;
    }
    let text = if is_injected(&text) {
        match typed_command(&text) {
            Some(command) => command,
            None => {
                thread.skipped().injected += 1;
                return;
            }
        }
    } else {
        text
    };
    let mut kept = message(value, fallback_id, HistoryRole::User, text);
    kept.said_by = said_by.map(str::to_owned);
    thread.push(kept);
}

fn assistant_line(thread: &mut Thread, value: &Value, fallback_id: &str) {
    // An API error notice and a `<synthetic>` reply are the host's words.
    if value.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true)
        || value.pointer("/message/model").and_then(Value::as_str) == Some("<synthetic>")
    {
        thread.skipped().system += 1;
        return;
    }
    let mut tools = Vec::new();
    let text = match value.pointer("/message/content") {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Array(blocks)) => {
            let mut texts = Vec::new();
            for block in blocks {
                match str_field(block, "type") {
                    Some("text") => texts.extend(str_field(block, "text")),
                    Some("tool_use" | "server_tool_use") => {
                        thread.skipped().tool_calls += 1;
                        tools.extend(str_field(block, "name").map(str::to_owned));
                    }
                    Some("thinking" | "redacted_thinking") => thread.skipped().thinking += 1,
                    _ => thread.skipped().other += 1,
                }
            }
            join_texts(&texts)
        }
        _ => String::new(),
    };
    if text.is_empty() {
        if tools.is_empty() && value.pointer("/message/content").is_none() {
            thread.skipped().empty += 1;
        }
        thread.tools(tools);
        return;
    }
    let mut kept = message(value, fallback_id, HistoryRole::Assistant, text);
    kept.tools = tools;
    thread.push(kept);
}

/// A prompt the person typed while the assistant was busy arrives as a queued
/// command attachment (`commandMode: prompt` in current releases, no mode in
/// older ones); every other attachment is context the host added. The queued
/// prompt's own id is its `source_uuid`, so a copy of it lands once.
fn attachment_line(
    thread: &mut Thread,
    value: &Value,
    fallback_id: &str,
    said_by: Option<&'static str>,
) {
    let attachment = value.get("attachment").unwrap_or(&Value::Null);
    let typed = str_field(attachment, "type") == Some("queued_command")
        && str_field(attachment, "commandMode").is_none_or(|mode| mode == "prompt")
        && !foreign_origin(attachment.get("origin"));
    if !typed {
        thread.skipped().injected += 1;
        return;
    }
    let text = user_text(attachment.get("prompt"), thread.skipped());
    if text.is_empty() || is_injected(&text) {
        thread.skipped().injected += 1;
        return;
    }
    let mut kept = message(value, fallback_id, HistoryRole::User, text);
    if let Some(source) = str_field(attachment, "source_uuid") {
        source.clone_into(&mut kept.native_id);
    }
    kept.said_by = said_by.map(str::to_owned);
    thread.push(kept);
}

/// The log's rows whole, in its order: every line of a person's or the
/// assistant's under its own uuid, the results, the host's notices and what it
/// attached. Titles, modes, snapshots and the like are no messages. A prompt
/// from the queue is the row that queued it, where it was handed over.
pub(super) fn whole(rows: Vec<Row<'_>>, file: &HistoryFile) -> Log {
    let (threads, mut said) = agent::said(read(rows.iter().map(Row::record), file));
    let (mut queue, mut helpers) = (BTreeMap::new(), BTreeSet::new());
    let mut messages = Vec::new();
    for mut row in rows {
        let said = said.remove(&row.line);
        if str_field(&row.value, "type") == Some("queue-operation") {
            queue.insert(row.line, row);
            let Some(queued) = said.as_ref().and_then(|said| queue.remove(&said.words)) else {
                continue;
            };
            row = queued;
        }
        let main = &threads[0];
        let agent = sidechain(main.kind, &row.value);
        let agent = agent.map(|agent| sidechain_id(&main.native_id, agent));
        let thread = agent.and_then(|id| threads.iter().position(|thread| thread.native_id == id));
        let thread = thread.unwrap_or_default();
        let side = (threads[thread].kind != HistoryThreadKind::Main).then_some(DELEGATING_AGENT);
        let fallback_id = line_id(&main.native_id, row.line);
        let Some(mut message) = unsaid(row, fallback_id, side, &mut helpers) else {
            continue;
        };
        message.thread = thread;
        if let Some(said) = said {
            message.say(said.message);
        }
        messages.push(message);
    }
    Log { threads, messages }
}

/// A row before the text reader's word on what was said on it; `None` for
/// bookkeeping. `side` is who speaks on its thread's user side when the log
/// says that it is not the person.
fn unsaid(
    mut row: Row<'_>,
    fallback_id: String,
    side: Option<&str>,
    helpers: &mut BTreeSet<String>,
) -> Option<Message> {
    let stated = |name| str_field(&row.value, name).map(str::to_owned);
    let kind = stated("type")?;
    let mut message = Message {
        id: stated("uuid").unwrap_or(fallback_id),
        parent_id: stated("parentUuid"),
        branch: stated("gitBranch"),
        at_ms: time_field(&row.value, "timestamp"),
        ..Message::default()
    };
    let host_wrote = host_wrote_user_row(&row.value);
    let mut fields = row.fields();
    let system = || "system".to_owned();
    (message.role, message.parts) = match kind.as_str() {
        "user" | "assistant" => {
            let mut said = agent::inner(&mut fields, "message");
            // No model wrote a reply that the host made up.
            if said.get("model").is_some_and(|model| model != "<synthetic>") {
                message.model = agent::taken(&mut said, "model");
            }
            let role = agent::taken(&mut said, "role").unwrap_or(kind);
            let content = said.remove("content").unwrap_or_default();
            agent::put_back(&mut fields, "message", said);
            // The Messages wire leaves the flag out of a client tool's result that is no error.
            (role, agent::parts(content, row.raw, "/message/content", Some(false)))
        }
        "attachment" => attached(&mut fields, row.raw),
        "queue-operation" => {
            let queued = agent::taken(&mut fields, "content");
            ("user".to_owned(), agent::texts(queued))
        }
        "system" => (system(), agent::texts(agent::taken(&mut fields, "content"))),
        "progress" if starts_helper(&mut fields, helpers) => (system(), Vec::new()),
        _ => return None,
    };
    message.stated = fields;
    message.leave(host_wrote, side);
    Some(message)
}

/// What an attachment is: a prompt queued while the assistant was busy is of
/// the user side; any other is context the host added, whole as it states it.
fn attached(fields: &mut Fields, raw: &str) -> (String, Vec<Value>) {
    let attachment = fields.get_mut("attachment").and_then(Value::as_object_mut);
    let queued = |it: &&mut Fields| it.get("type").is_some_and(|kind| kind == "queued_command");
    let Some(prompt) = attachment.filter(queued).and_then(|it| it.remove("prompt")) else {
        return ("system".to_owned(), Vec::new());
    };
    ("user".to_owned(), agent::parts(prompt, raw, "/attachment/prompt", None))
}

/// Whether a progress line is the first to tie a helper to the call that
/// started it. Such lines repeat what the helper said and did, which is its own
/// thread's to say: the tie alone is kept.
fn starts_helper(fields: &mut Fields, helpers: &mut BTreeSet<String>) -> bool {
    let called = fields.get("parentToolUseID").is_some_and(Value::is_string);
    let Some(data) = fields.get_mut("data").and_then(Value::as_object_mut) else {
        return false;
    };
    data.retain(|name, _| matches!(name.as_str(), "type" | "agentId"));
    let helper = data.get("agentId").and_then(Value::as_str);
    called && helper.is_some_and(|helper| helpers.insert(helper.to_owned()))
}
