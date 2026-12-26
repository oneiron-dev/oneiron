//! The session logs of Claude Code, Codex, Cursor and GitHub Copilot, whole: one message for each
//! row that says, thinks, calls, returns or announces something, its parts in the row's own order.
//! The text is handed in; no agent runs and no tool is called. For Talk's keeper, `body/session.rs`
//! calls `session.rs`, which dispatches to these harness readers through `HistoryFile`, not
//! through `AgentLogSource` as a top-level adapter.
//!
//! A log is parsed once. Its rows go to the harness's text reader, which says what was spoken, by
//! whom and under which id (Claude Code's queue, Codex's second view of a message, the ids of rows
//! that have none), and then, whole, into the messages. So `content` is what the text reader gives
//! for the row, and is empty where it gives nothing: a tool's words, a thought and what a host put
//! on the user's side are parts, and are nobody's speech.
//!
//! What a row states beside its parts stays on its message under the log's own names, so nothing
//! has to be guessed later. What a row does not state is left out or null, never made up.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use serde::de::IgnoredAny;
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use super::text::{join_texts, json_record};
use super::{
    HistoryConversation, HistoryFile, HistoryMessage, UNKNOWN_SPEAKER, claude_code, codex, copilot,
    cursor,
};
use crate::ingest_error::{IngestError, IngestResult};
use crate::normalized::{
    IngestSource, NormalizedIngestBatch, NormalizedIngestRecord, ParsedImport, ParsedMessage,
};

pub(super) type Fields = Map<String, Value>;

/// The session log of one coding agent, as one of the import's sources.
#[derive(Debug, Clone)]
pub struct AgentLogSource {
    harness: Harness,
    file: HistoryFile,
}

impl AgentLogSource {
    /// The log `file` names, as `harness` (`claude-code`, `codex`, `cursor` or `copilot`) wrote it.
    ///
    /// # Errors
    ///
    /// [`IngestError::UnsupportedSchema`] for any other harness.
    pub fn new(harness: &str, file: HistoryFile) -> IngestResult<Self> {
        let harness = Harness::named(harness)?;
        Ok(Self { harness, file })
    }
}

impl IngestSource for AgentLogSource {
    fn normalize(&self, input: &str) -> IngestResult<NormalizedIngestBatch> {
        Ok(self.parse_import(input, 0)?.normalized)
    }

    /// Every row is a message; the records are the messages that hold spoken words.
    fn parse_import(&self, input: &str, recorded_at: u64) -> IngestResult<ParsedImport> {
        let source_id = self.harness.name();
        let log = self.harness.read(&self.file, input)?;
        let messages: Vec<ParsedMessage> = log
            .messages
            .iter()
            .map(|message| message.parsed(&log.threads, source_id, recorded_at))
            .collect();
        Ok(ParsedImport {
            normalized: NormalizedIngestBatch {
                source_id,
                records: messages.iter().filter_map(record).collect(),
                claims: Vec::new(),
                entities: Vec::new(),
                note_fallback: None,
            },
            messages,
            resource_uris: Vec::new(),
        })
    }
}

impl HistoryFile {
    /// The session log of `harness` (`claude-code`, `codex`, `cursor` or `copilot`) as one message
    /// for each row, in the log's order: [`ParsedMessage`]'s fields, the ordered `parts`, and,
    /// where the log states them:
    ///
    /// - `model`: the one that wrote an assistant's row;
    /// - `aliases`: the other ids of the message, such as the one an earlier read of the growing
    ///   log gave it;
    /// - `parentId`: the row this one follows; `parent`: the conversation this one belongs to;
    /// - `cwd`, `branch` and `startedAt` (Unix milliseconds): where and when the session ran;
    /// - all else the row holds, under the log's own names.
    ///
    /// Ids are the text reader's: the log's own, qualified where they are only unique within it.
    /// `role` is as the row states it, `tool` for a return that states none. `speakerId` names who
    /// spoke on the user's side when the log says it was not the person: the delegating agent, or
    /// `unknown` for words a host put there.
    ///
    /// A part is a `text`, a `reasoning`, a `tool_call`, a `tool_result` or an `image`; a block of
    /// a type that is none of these keeps its own type as its `kind`. A call whose `input` says
    /// less than the log spells keeps the spelling beside it as `arguments`.
    ///
    /// # Errors
    ///
    /// [`IngestError::UnsupportedSchema`] for another harness, and for a text in which no line is
    /// a record. One line that is none is passed over, as the text readers count it and go on: the
    /// last line of a live session is often half-written, and the next read has it whole.
    pub fn agent_messages(
        &self,
        harness: &str,
        input: &str,
        recorded_at: u64,
    ) -> IngestResult<Vec<Value>> {
        self.agent_messages_with_reparsed(harness, input, recorded_at)
            .map(|(messages, _)| messages)
    }

    /// Like [`Self::agent_messages`], also returning the exact RFC 6901 pointer prefixes
    /// (e.g. `"/messages/0/parts/0/input"`) whose values were reparsed from a depth-0 JSON-encoded
    /// string, so every string beneath them is already depth-1 decoded.
    pub(crate) fn agent_messages_with_reparsed(
        &self,
        harness: &str,
        input: &str,
        recorded_at: u64,
    ) -> IngestResult<(Vec<Value>, Vec<String>)> {
        let harness = Harness::named(harness)?;
        let Log { threads, messages } = harness.read(self, input)?;
        let mut out = Vec::with_capacity(messages.len());
        let mut reparsed = Vec::new();
        for (idx, mut message) in messages.into_iter().enumerate() {
            for rel in std::mem::take(&mut message.reparsed_paths) {
                reparsed.push(format!("/messages/{idx}{rel}"));
            }
            out.push(message.envelope(&threads, harness.name(), recorded_at));
        }
        Ok((out, reparsed))
    }
}

/// The spoken words of a message, by who the log says spoke, else by its role.
fn record(message: &ParsedMessage) -> Option<NormalizedIngestRecord> {
    let speaker = message.speaker_id.as_ref().unwrap_or(&message.role);
    (!message.content.trim().is_empty()).then(|| NormalizedIngestRecord {
        source_record_id: message.message_id.clone(),
        thread_id: Some(message.conversation_id.clone()),
        speaker: Some(speaker.clone()),
        occurred_at: message.occurred_at,
        text: message.content.clone(),
    })
}

/// The agents whose logs are read here.
#[derive(Debug, Clone, Copy)]
enum Harness {
    ClaudeCode,
    Codex,
    Cursor,
    Copilot,
}

impl Harness {
    const ALL: [Self; 4] = [Self::ClaudeCode, Self::Codex, Self::Cursor, Self::Copilot];

    const fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Copilot => "copilot",
        }
    }

    fn named(name: &str) -> IngestResult<Self> {
        let known = Self::ALL.into_iter().find(|harness| harness.name() == name);
        known.ok_or_else(|| IngestError::UnsupportedSchema {
            source_id: "agent-log",
            expected: "claude-code, codex, cursor or copilot",
            found: name.to_owned(),
        })
    }

    /// Whether a JSON object is a record of this harness's log. Cursor's and Copilot's are told by
    /// their form, as [`super::decode_hook_transcript`] tells them. The other two have rows of many
    /// forms.
    fn wrote(self, value: &Value) -> bool {
        match self {
            Self::ClaudeCode | Self::Codex => true,
            Self::Cursor => cursor::is_record(value) || cursor::is_message(value),
            Self::Copilot => copilot::is_event(value),
        }
    }

    fn read(self, file: &HistoryFile, input: &str) -> IngestResult<Log> {
        let rows = self.rows(input)?;
        Ok(match self {
            Self::ClaudeCode => claude_code::whole(rows, file),
            Self::Codex => codex::whole(rows, file),
            Self::Cursor => cursor::whole(rows, file),
            Self::Copilot => copilot::whole(rows, file),
        })
    }

    /// The log's records. A text with none is refused, unless all it has is a line not yet whole.
    fn rows(self, input: &str) -> IngestResult<Vec<Row<'_>>> {
        let lines = input.lines().enumerate();
        let row = |(line, raw)| {
            // No bound on a line: the caller holds the text, and one left out would go unseen.
            let value = json_record(raw, usize::MAX)?;
            self.wrote(&value).then_some(Row { line, raw, value })
        };
        let rows: Vec<Row<'_>> = lines.filter_map(row).collect();
        if !rows.is_empty() {
            return Ok(rows);
        }
        let whole = |raw: &&str| {
            let read = serde_json::from_str::<IgnoredAny>(raw);
            !raw.trim().is_empty() && !read.is_err_and(|error| error.is_eof())
        };
        match input.lines().filter(whole).count() {
            0 => Ok(rows),
            unread => Err(IngestError::UnsupportedSchema {
                source_id: self.name(),
                expected: "a session log of this harness",
                found: format!("{unread} line(s), none a record of it"),
            }),
        }
    }
}

/// One line of a log that is a record.
pub(super) struct Row<'a> {
    pub(super) line: usize,
    /// The line as it is spelled.
    pub(super) raw: &'a str,
    pub(super) value: Value,
}

impl Row<'_> {
    /// The row as the text readers take it.
    pub(super) fn record(&self) -> (usize, Option<&Value>) {
        (self.line, Some(&self.value))
    }

    /// The row's own fields, moved out of it.
    pub(super) fn fields(&mut self) -> Fields {
        match self.value.take() {
            Value::Object(fields) => fields,
            _ => Fields::new(),
        }
    }
}

/// A conversation as its text reader keeps it, and the lines each of its messages came from: the
/// one it stands at, and the one that holds its words.
pub(super) struct Kept {
    pub(super) conversation: HistoryConversation,
    pub(super) lines: Vec<(usize, usize)>,
}

/// What the text reader kept of a line: the message, and the line that holds its words.
pub(super) struct Said {
    pub(super) words: usize,
    pub(super) message: HistoryMessage,
}

/// The conversations of a log, and every message moved out of them to the line it stands at.
pub(super) fn said(kept: Vec<Kept>) -> (Vec<HistoryConversation>, BTreeMap<usize, Said>) {
    let (mut threads, mut said) = (Vec::new(), BTreeMap::new());
    for Kept {
        mut conversation,
        lines,
    } in kept
    {
        let messages = std::mem::take(&mut conversation.messages);
        for ((line, words), message) in lines.into_iter().zip(messages) {
            said.insert(line, Said { words, message });
        }
        threads.push(conversation);
    }
    (threads, said)
}

/// A log, read: its conversations and the messages of all of them, in the log's order.
pub(super) struct Log {
    pub(super) threads: Vec<HistoryConversation>,
    pub(super) messages: Vec<Message>,
}

/// One row of a log, whole.
#[derive(Default)]
pub(super) struct Message {
    /// Its conversation's place in [`Log::threads`].
    pub(super) thread: usize,
    pub(super) id: String,
    pub(super) role: String,
    /// What was said on it; empty when nobody spoke.
    pub(super) content: String,
    pub(super) speaker: Option<String>,
    pub(super) at_ms: Option<u64>,
    pub(super) model: Option<String>,
    pub(super) aliases: Vec<String>,
    pub(super) parent_id: Option<String>,
    pub(super) branch: Option<String>,
    pub(super) parts: Vec<Value>,
    /// What else the row holds, under its own names.
    pub(super) stated: Fields,
    /// Relative JSON pointers inside the emitted message envelope (e.g. `"/parts/0/input"`)
    /// whose values were reparsed from a depth-0 JSON-encoded string.
    pub(super) reparsed_paths: Vec<String>,
}

impl Message {
    /// Takes what the text reader kept of the row: its words, who said them and its ids. An id of
    /// the row's own that is another one stays known.
    pub(super) fn say(&mut self, message: HistoryMessage) {
        let own = std::mem::replace(&mut self.id, message.native_id);
        let own = Some(own).filter(|own| !own.is_empty() && *own != self.id);
        self.aliases.extend(message.alias.into_iter().chain(own));
        self.content = message.text;
        self.speaker = message.said_by;
        self.at_ms = message.at_ms;
    }

    /// Settles whose a row is that the text reader left. A system's words are its own. On the
    /// user's side, words that nobody is known to have typed are `unknown`'s, what a tool gave back
    /// is no one's, and all else (a picture alone) is from `side`, whoever speaks there.
    pub(super) fn leave(&mut self, host_wrote: bool, side: Option<&str>) {
        let of = |kind: &'static str| self.parts.iter().filter(move |part| part["kind"] == kind);
        let words: Vec<&str> = of("text")
            .filter_map(|part| part["text"].as_str())
            .collect();
        let (words, returned) = (join_texts(&words), of("tool_result").next().is_some());
        match self.role.as_str() {
            "system" | "developer" => self.content = words,
            "user" if host_wrote || !words.is_empty() => {
                self.speaker = Some(UNKNOWN_SPEAKER.to_owned());
            }
            "user" if !returned => self.speaker = side.map(str::to_owned),
            _ => {}
        }
    }

    /// The row in the import's own shape.
    fn parsed(
        &self,
        threads: &[HistoryConversation],
        source_id: &str,
        recorded_at: u64,
    ) -> ParsedMessage {
        ParsedMessage {
            message_id: self.id.clone(),
            conversation_id: threads[self.thread].native_id.clone(),
            platform_source: source_id.to_owned(),
            role: self.role.clone(),
            content: self.content.clone(),
            speaker_id: self.speaker.clone(),
            occurred_at: self.at_ms,
            recorded_at,
            character_card: None,
            is_group_chat: false,
        }
    }

    fn envelope(
        mut self,
        threads: &[HistoryConversation],
        source_id: &str,
        recorded_at: u64,
    ) -> Value {
        let mut own = json!(self.parsed(threads, source_id, recorded_at));
        own["parts"] = Value::Array(self.parts);
        let thread = &threads[self.thread];
        // A row that names its folder is where it says; another is where its session ran.
        let cwd = self
            .stated
            .remove("cwd")
            .or_else(|| thread.cwd.as_ref().map(|cwd| json!(cwd)));
        let aliases = (!self.aliases.is_empty()).then(|| json!(self.aliases));
        for (name, stated) in [
            ("model", self.model.map(Value::String)),
            ("aliases", aliases),
            ("parentId", self.parent_id.map(Value::String)),
            ("parent", thread.parent.as_ref().map(|parent| json!(parent))),
            ("cwd", cwd),
            ("branch", self.branch.map(Value::String)),
            ("startedAt", thread.started_at_ms.map(|at| json!(at))),
        ] {
            if let Some(stated) = stated {
                own[name] = stated;
            }
        }
        beside(own, self.stated)
    }
}

/// Ids for rows the log gives none. A call and its return are known by the call's own id within the
/// session, any other row by the last spoken message and what the row is. The words of a log chain
/// their ids the same way ([`codex::chained_id`]). So a log that grows, and another that begins
/// with a copy of it, both give such a row the id it had.
pub(super) struct Places {
    session: String,
    last: String,
    given: HashMap<String, usize>,
}

impl Places {
    pub(super) fn of(session: String) -> Self {
        let last = session.clone();
        Self {
            session,
            last,
            given: HashMap::new(),
        }
    }

    /// Goes on in `session`: what came before is a copy of another's history.
    pub(super) fn begin(&mut self, session: String) {
        self.last.clone_from(&session);
        self.session = session;
    }

    /// Moves on to a spoken message. Its alias is the id it had before the log gave it one.
    pub(super) fn follow(&mut self, message: &HistoryMessage) {
        self.last
            .clone_from(message.alias.as_ref().unwrap_or(&message.native_id));
    }

    pub(super) fn id(&mut self, name: &str) -> String {
        self.give(format!("{}/{name}", self.last))
    }

    pub(super) fn of_call(&mut self, name: &str) -> String {
        self.give(format!("{}/{name}", self.session))
    }

    /// `id`, or, when another row has it, the next that is free.
    fn give(&mut self, id: String) -> String {
        let count = self.given.entry(id.clone()).or_default();
        *count += 1;
        match count {
            1 => id,
            count => format!("{id}/{count}"),
        }
    }
}

/// The object a row holds under `name`, moved out of it; an empty one where it holds none.
pub(super) fn inner(fields: &mut Fields, name: &str) -> Fields {
    let inner = fields.get_mut(name).and_then(Value::as_object_mut);
    inner.map(std::mem::take).unwrap_or_default()
}

/// Puts back under `name` what was not taken out of [`inner`].
pub(super) fn put_back(fields: &mut Fields, name: &str, rest: Fields) {
    if !rest.is_empty() {
        fields.insert(name.to_owned(), Value::Object(rest));
    } else if fields.get(name).is_some_and(Value::is_object) {
        fields.remove(name);
    }
}

/// A text field, moved out of the row; one that holds anything else stays.
pub(super) fn taken(fields: &mut Fields, name: &str) -> Option<String> {
    match fields.remove(name)? {
        Value::String(text) => Some(text),
        other => {
            fields.insert(name.to_owned(), other);
            None
        }
    }
}

/// `own` with what the log states beside it. A name `own` holds is never the log's to set: source
/// data does not speak for the import.
pub(super) fn beside(mut own: Value, stated: Fields) -> Value {
    if let Value::Object(own) = &mut own {
        for (name, value) in stated {
            own.entry(name).or_insert(value);
        }
    }
    own
}

pub(super) fn text(text: Value) -> Value {
    json!({"kind": "text", "text": text})
}

/// The one part of a row that holds a plain text; none for an empty one.
pub(super) fn texts(words: Option<String>) -> Vec<Value> {
    let words = words.filter(|words| !words.is_empty());
    words.map(|words| text(json!(words))).into_iter().collect()
}

/// A thought: its legible `text`, empty where the log holds it sealed, and beside it what the log
/// states of it, its signature or its sealed data.
pub(super) fn reasoning(text: Value, stated: Fields) -> Value {
    let text = if text.is_null() { json!("") } else { text };
    beside(json!({"kind": "reasoning", "text": text}), stated)
}

/// A call, by the id the log states or by none. `spelled` is its input as the log spells it.
pub(super) fn call(
    id: Option<Value>,
    name: Value,
    input: Value,
    spelled: Option<&str>,
    stated: Fields,
) -> Value {
    let spelled = spelled.filter(|spelled| shape(spelled) != shape(&input.to_string()));
    let mut part = json!({"kind": "tool_call", "id": named(id), "name": name, "input": input});
    if let Some(spelled) = spelled {
        part["arguments"] = json!(spelled);
    }
    beside(part, stated)
}

/// What came back from a call. `is_error` is null where the log does not say, never a success.
pub(super) fn returned(
    id: Option<Value>,
    output: Value,
    is_error: Option<bool>,
    stated: Fields,
) -> Value {
    let part =
        json!({"kind": "tool_result", "id": named(id), "output": output, "is_error": is_error});
    beside(part, stated)
}

pub(super) fn image(stated: Fields) -> Value {
    beside(json!({"kind": "image"}), stated)
}

/// A block of a type that is none of the contract's kinds, whole. Its own type is its kind, unless
/// it would pass for one of them.
pub(super) fn other(block: Fields) -> Value {
    const KINDS: [&str; 5] = ["text", "reasoning", "tool_call", "tool_result", "image"];
    let kind = block.get("type").and_then(Value::as_str);
    let kind = kind.filter(|kind| !kind.is_empty() && !KINDS.contains(kind));
    beside(json!({"kind": kind.unwrap_or("unknown")}), block)
}

/// An id the log states; an empty one names nothing.
fn named(id: Option<Value>) -> Value {
    id.filter(|id| id != "").unwrap_or_default()
}

/// The parts of a message's `content`, which stands at `path` in the line `raw`: a text, or blocks
/// of the Messages and Responses wires. `unflagged` is what a client's `tool_result` without an
/// error flag is. A server tool's result has none: it failed where its content says so, and where
/// that does not, the log does not say.
pub(super) fn parts(content: Value, raw: &str, path: &str, unflagged: Option<bool>) -> Vec<Value> {
    match content {
        Value::Null => Vec::new(),
        Value::Array(blocks) => {
            let block = |(at, block)| part(block, raw, &format!("{path}/{at}"), unflagged);
            blocks.into_iter().enumerate().map(block).collect()
        }
        Value::String(words) => texts(Some(words)),
        block => vec![part(block, raw, path, unflagged)],
    }
}

fn part(block: Value, raw: &str, path: &str, unflagged: Option<bool>) -> Value {
    let Value::Object(block) = block else {
        return json!({"kind": "unknown", "value": block});
    };
    let kind = block.get("type").and_then(Value::as_str);
    match kind.unwrap_or_default().to_owned().as_str() {
        kind @ ("text" | "input_text" | "output_text" | "Text") if has_text(&block) => {
            let mut block = plain(block, kind);
            beside(text(block.remove("text").unwrap_or_default()), block)
        }
        "thinking" | "redacted_thinking" => {
            let mut block = plain(block, "thinking");
            reasoning(block.remove("thinking").unwrap_or_default(), block)
        }
        kind @ ("image" | "input_image") => image(plain(block, kind)),
        "local_image" => image(block),
        kind if kind.ends_with("tool_use") => {
            let mut block = plain(block, "tool_use");
            let (id, name) = (block.remove("id"), block.remove("name").unwrap_or_default());
            let input = block.remove("input").unwrap_or_default();
            call(
                id,
                name,
                input,
                spelled(raw, &format!("{path}/input")),
                block,
            )
        }
        kind if kind.ends_with("tool_result") => {
            let mut block = plain(block, "tool_result");
            let (id, output) = (block.remove("tool_use_id"), block.remove("content"));
            let output = output.unwrap_or_default();
            let flag = block.remove("is_error").and_then(|flag| flag.as_bool());
            let unflagged = match kind {
                "tool_result" => unflagged,
                _ => holds_error(&output).then_some(true),
            };
            returned(id, output, flag.or(unflagged), block)
        }
        _ => other(block),
    }
}

/// Whether what a server tool gave back is an error by its type, or a list that holds one.
fn holds_error(output: &Value) -> bool {
    let is_error = |block: &Value| {
        let kind = block.get("type").and_then(Value::as_str);
        kind.is_some_and(|kind| kind.ends_with("_tool_result_error"))
    };
    match output {
        Value::Array(blocks) => blocks.iter().any(is_error),
        output => is_error(output),
    }
}

/// `block` without its type where that is `name`, the plain one of its kind: it says no more than
/// the kind does. Any other type stays on the part.
pub(super) fn plain(mut block: Fields, name: &str) -> Fields {
    if block.get("type").is_some_and(|stated| stated == name) {
        block.remove("type");
    }
    block
}

fn has_text(block: &Fields) -> bool {
    block.get("text").is_some_and(Value::is_string)
}

/// The text of the value that stands at `path` (as in a JSON pointer) in `json`, as it is spelled.
pub(super) fn spelled<'a>(json: &'a str, path: &str) -> Option<&'a str> {
    let mut at: &RawValue = serde_json::from_str(json).ok()?;
    for step in path.split('/').skip(1) {
        at = if at.get().starts_with('[') {
            let items: Vec<&RawValue> = serde_json::from_str(at.get()).ok()?;
            items.get(step.parse::<usize>().ok()?)?
        } else {
            let mut fields: HashMap<Cow<'_, str>, &RawValue> =
                serde_json::from_str(at.get()).ok()?;
            fields.remove(step)?
        };
    }
    Some(at.get())
}

/// What JSON says beside its strings: its nesting, its numbers as they are spelled, and how many
/// names it gives. Two spellings of one value differ here when parsing lost a digit or a name;
/// layout and escapes are no difference.
fn shape(json: &str) -> String {
    let (mut shape, mut quoted, mut escaped) = (String::new(), false, false);
    for letter in json.chars() {
        match letter {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => {
                quoted = !quoted;
                shape.push('"');
            }
            letter if !quoted && !letter.is_whitespace() => shape.push(letter),
            _ => {}
        }
    }
    shape
}
