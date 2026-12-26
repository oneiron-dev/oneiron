// PORTED FROM crates/oneiron/src/ingest/history/mod.rs @ fc850abbb26
//! The owner's own history, imported: ChatGPT and Claude.ai exports, the on-device Claude Code and Codex session
//! logs, and the GitHub Copilot or Cursor session log a coding agent's hook hands over.
//!
//! Each reader decodes the text of ONE source file into source conversations: the messages a person or an
//! assistant said, in order, with the source's own ids, parents and times. What a reader does not keep (tool calls
//! and results, reasoning, system prompts, injected context, attachments) it counts, so nothing is dropped
//! silently. Readers are pure: the host chooses the files and reads them, and nothing here touches a filesystem.
//!
//! The four coding agents' logs can also be read whole ([`HistoryFile::agent_messages`], [`AgentLogSource`]): every
//! row that says, thinks, calls or returns something is a message of its own, with typed parts in the log's order.

mod agent;
mod chatgpt;
mod claude;
pub mod claude_code;
mod codex;
mod copilot;
mod cursor;
mod text;
pub mod slack;
mod tree;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod slack_tests;

use serde::Serialize;

use crate::ingest_error::{IngestError, IngestResult};

pub use agent::AgentLogSource;
pub(crate) use agent::beside;
pub use text::MAX_RECORD_BYTES;

/// [`HistoryMessage::said_by`] for the user side of a subagent's or a spawned
/// agent's thread: the agent that delegated the task, never the owner.
pub const DELEGATING_AGENT: &str = "delegating_agent";

/// [`HistoryMessage::said_by`] for user-side words the source does not say
/// were the owner's or an agent's, such as copied history whose thread a copy
/// left out. Never read as the owner's; a later import that knows the
/// speaker lands the words again.
pub const UNKNOWN_SPEAKER: &str = "unknown";

/// The source id of a hook's transcript, in its refusal.
pub const HOOK_TRANSCRIPT_SOURCE_ID: &str = "hook-transcript";

/// A ChatGPT export's `conversations.json`, read whole: one conversation for each thread of its message trees.
///
/// # Errors
///
/// [`IngestError`] when the document is not the export's layout or one conversation is past `record_bytes`
/// (`import.parse.bounds.record_bytes`; [`usize::MAX`] where nobody has set one).
pub fn decode_chatgpt_export(text: &str, record_bytes: usize) -> IngestResult<Vec<HistoryConversation>> {
    chatgpt::decode(text, record_bytes)
}

/// A Claude.ai export's `conversations.json`, read whole.
///
/// # Errors
///
/// As [`decode_chatgpt_export`].
pub fn decode_claude_export(text: &str, record_bytes: usize) -> IngestResult<Vec<HistoryConversation>> {
    claude::decode(text, record_bytes)
}

/// One Claude Code session log (or a subagent's, named by `file.parent`). An unreadable line is counted, not fatal:
/// the last line of a live session is often half-written.
#[must_use]
pub fn decode_claude_code_log(text: &str, file: &HistoryFile, record_bytes: usize) -> Vec<HistoryConversation> {
    claude_code::decode(text, file, record_bytes)
}

/// One Codex rollout log; an unreadable line is counted, not fatal.
#[must_use]
pub fn decode_codex_rollout(text: &str, file: &HistoryFile, record_bytes: usize) -> Vec<HistoryConversation> {
    codex::decode(text, file, record_bytes)
}

/// A hook's transcript: the first record a GitHub Copilot or a Cursor log
/// writes picks that reader, which then reads the whole file. A file with no
/// such record is refused with its line count, never landed as an empty
/// conversation; an empty file holds nothing to land.
///
/// # Errors
///
/// [`IngestError::UnsupportedSchema`] with the count of unreadable lines.
pub fn decode_hook_transcript(
    text: &str,
    file: &HistoryFile,
    record_bytes: usize,
) -> IngestResult<Vec<HistoryConversation>> {
    let mut unreadable = 0_u64;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match text::json_record(line, record_bytes) {
            Some(record) if copilot::is_event(&record) => return Ok(copilot::decode(text, file, record_bytes)),
            Some(record) if cursor::is_record(&record) => return Ok(cursor::decode(text, file, record_bytes)),
            _ => unreadable += 1,
        }
    }
    if unreadable == 0 {
        return Ok(Vec::new());
    }
    Err(IngestError::UnsupportedSchema {
        source_id: HOOK_TRANSCRIPT_SOURCE_ID,
        expected: "a GitHub Copilot or Cursor transcript",
        found: format!("{unreadable} unreadable line(s), none a record of either"),
    })
}

/// Which file a session-log reader is reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryFile {
    /// The file name without its extension: a Claude Code session id or
    /// `agent-<id>`, a Codex `rollout-<time>-<id>`, a Copilot or Cursor
    /// session id (for a Copilot CLI `events.jsonl`, its session folder's).
    pub stem: String,
    /// A Claude Code or Cursor subagent log (under `<session>/subagents/`);
    /// `parent` is then the session it ran in.
    pub parent: Option<String>,
}

/// Which side of a source conversation a message is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRole {
    User,
    Assistant,
}

/// One kept message, as its source recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryMessage {
    /// The source's own id for the message, unique within the source (a reader
    /// qualifies an id the source only keeps unique per session).
    pub native_id: String,
    pub parent_id: Option<String>,
    pub role: HistoryRole,
    pub text: String,
    /// Unix milliseconds, when the source recorded one for this message.
    pub at_ms: Option<u64>,
    /// Who spoke on the user side when it was not the owner: in a subagent's
    /// log that is the agent that delegated the task ([`DELEGATING_AGENT`]);
    /// in a shared source, the member who spoke (`slack:<member id>`); [`UNKNOWN_SPEAKER`] when the source does not say.
    pub said_by: Option<String>,
    /// Names of the tools this assistant message went on to call. The calls
    /// and their results are counted in [`HistorySkips`], not kept.
    pub tools: Vec<String>,
    /// The id an earlier read of a growing log gave this message: a Codex
    /// reply logged first as its event alone, with its item (and the item's
    /// own id) after it; a Claude Code prompt handed over from the queue
    /// before its own copy was logged. The import knows the message by
    /// either id.
    pub alias: Option<String>,
    /// The model that wrote an assistant message, as the source states it (Claude Code's `message.model`, a Codex
    /// rollout's `turn_context`, a ChatGPT export's `metadata.model_slug`); `None` where it states none.
    pub model: Option<String>,
}

/// How a conversation relates to the source's main thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryThreadKind {
    /// The conversation as it was first written.
    Main,
    /// An edit or regeneration the source kept, with what followed it.
    Branch,
    /// A Claude Code sidechain recorded inside its session's log.
    Sidechain,
    /// A subagent's own log (Claude Code subagent, Codex spawned or forked thread).
    Subagent,
}

impl HistoryThreadKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Branch => "branch",
            Self::Sidechain => "sidechain",
            Self::Subagent => "subagent",
        }
    }
}

/// One source conversation, decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryConversation {
    /// The source's id, qualified for a branch, sidechain or subagent thread.
    pub native_id: String,
    pub kind: HistoryThreadKind,
    /// The conversation a branch, sidechain or subagent thread belongs to.
    pub parent: Option<String>,
    pub title: Option<String>,
    /// Unix milliseconds, when the source recorded when it started.
    pub started_at_ms: Option<u64>,
    /// When this thread itself began, when its source records that apart from
    /// its messages (a Codex rollout's own meta). The import makes the
    /// conversation occur then; otherwise it occurs with its first message
    /// that landed, since a resumed or forked log's first lines are copies
    /// of another conversation's.
    pub own_started_at_ms: Option<u64>,
    /// The folder the session ran in, when the source records one (a coding
    /// agent's working directory).
    pub cwd: Option<String>,
    pub messages: Vec<HistoryMessage>,
    pub skipped: HistorySkips,
    /// The source's own sharing of the conversation, when the source keeps
    /// one (ARCH-0027 #import-audience). `None` lands it private to the
    /// importer, as every source without sharing data does.
    pub sharing: Option<HistorySharing>,
}

/// A source's own sharing of one conversation: the unit the source shares
/// by and the people it shares that unit with. Every conversation of one
/// container reads under one source policy, so a later import that names
/// fewer members takes the read away from those it no longer names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySharing {
    /// The source's own sharing unit, stable from one export to the next
    /// (for a chat workspace's channel, `<workspace>:<channel>`).
    pub container: String,
    /// The people the source shares the container with.
    pub members: Vec<HistoryMember>,
}

/// Who reads a conversation the source shared, as an import report counts
/// it: no names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct HistorySharingCounts {
    /// The PERSONs that read it: the members the owner mapped, and the
    /// importer.
    pub readers: u32,
    /// Members the owner mapped to no PERSON: contacts, who read nothing.
    pub unmapped: u32,
}

/// One person a source shares a container with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryMember {
    /// The source's own id for the person.
    pub provider_id: String,
    /// The name the source shows for the person.
    pub name: Option<String>,
    /// The vault PERSON the owner says the member is (its 16-byte id; the spine gives it the core's type). A
    /// member with none, and not the importer, is a contact: its name and words are kept and it reads nothing.
    pub person: Option<[u8; 16]>,
    /// The importer's own member on the source: it reads as the importer,
    /// who reads every conversation it imports.
    pub importer: bool,
}

/// A member of a shared source with the email address the source gives it, for the import to propose a PERSON for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryMemberAddress {
    pub provider_id: String,
    pub email: Option<String>,
}

impl HistoryConversation {
    fn new(native_id: String, kind: HistoryThreadKind, parent: Option<String>) -> Self {
        Self {
            native_id,
            kind,
            parent,
            title: None,
            started_at_ms: None,
            own_started_at_ms: None,
            cwd: None,
            messages: Vec::new(),
            skipped: HistorySkips::default(),
            sharing: None,
        }
    }

    /// Tool calls label the assistant message they follow, or else the next.
    fn attach_tools(&mut self, pending_tools: &mut Vec<String>, names: Vec<String>) {
        match self.messages.last_mut() {
            Some(last) if last.role == HistoryRole::Assistant => last.tools.extend(names),
            _ => pending_tools.extend(names),
        }
    }
}

/// A branch that kept nothing (a regenerated tool call, say) still
/// counts what it held, on the main thread.
fn roll_up_empty_branch(
    out: &mut [HistoryConversation],
    number: usize,
    thread: &HistoryConversation,
) -> bool {
    if number > 0 && thread.messages.is_empty() {
        out[0].skipped.add(&thread.skipped);
        return true;
    }
    false
}

/// Earliest first, so a session's own lines land in it before a resumed or
/// forked session's copies of them are seen. A resumed Claude Code session
/// starts with copies of the original's lines, times and all; the original
/// ends first.
pub fn earliest_first(conversations: &mut [HistoryConversation]) {
    conversations.sort_by_cached_key(order_key);
}

/// Where [`earliest_first`] puts a conversation: when it started, then when
/// it ended.
fn order_key(conversation: &HistoryConversation) -> (u64, u64, String) {
    let ended = conversation
        .messages
        .iter()
        .filter_map(|message| message.at_ms)
        .max();
    (
        conversation.started_at_ms.unwrap_or(u64::MAX),
        ended.unwrap_or(u64::MAX),
        conversation.native_id.clone(),
    )
}

/// What a reader saw and did not keep, by kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct HistorySkips {
    pub tool_calls: u32,
    pub tool_results: u32,
    pub thinking: u32,
    /// System and developer prompts, instructions, engine notices.
    pub system: u32,
    /// Context a host put on the user side: reminders, notifications, command
    /// output, compaction summaries, messages between agents.
    pub injected: u32,
    /// Images and files.
    pub attachments: u32,
    pub empty: u32,
    /// A second representation of a kept message (Codex events and response
    /// items), or a message id seen twice.
    pub duplicates: u32,
    /// Bookkeeping lines: titles, modes, costs, snapshots, token counts.
    pub other: u32,
    /// Lines that are not JSON objects; for a hook transcript, also lines
    /// that are not a record its reader knows.
    pub unreadable: u32,
}

impl HistorySkips {
    /// Adds another conversation's counts to these.
    pub fn add(&mut self, other: &Self) {
        let Self {
            tool_calls,
            tool_results,
            thinking,
            system,
            injected,
            attachments,
            empty,
            duplicates,
            other: bookkeeping,
            unreadable,
        } = other;
        self.tool_calls += tool_calls;
        self.tool_results += tool_results;
        self.thinking += thinking;
        self.system += system;
        self.injected += injected;
        self.attachments += attachments;
        self.empty += empty;
        self.duplicates += duplicates;
        self.other += bookkeeping;
        self.unreadable += unreadable;
    }
}

/// Detects whether a hook transcript belongs to Copilot CLI or Cursor from its first record.
pub(crate) fn detect_hook_harness(text: &str) -> Option<&'static str> {
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if let Some(record) = text::json_record(line, usize::MAX) {
            if copilot::is_event(&record) {
                return Some("copilot");
            }
            if cursor::is_record(&record) || cursor::is_message(&record) {
                return Some("cursor");
            }
        }
    }
    None
}
