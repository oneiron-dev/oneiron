//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`), the
//! output bytes of each verb and the requests and answers of the port `import.source`, encoded with postcard.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const UPLOAD_PUT: Name = Name::new("import.form.upload_put");
    pub const UPLOADED: Name = Name::new("import.form.uploaded");
    pub const UPLOAD_NAMED: Name = Name::new("import.form.upload_named");
    pub const ATTACH: Name = Name::new("import.form.attach");
    pub const SOURCE_NAMED: Name = Name::new("import.form.source_named");
    pub const SOURCE_STATED: Name = Name::new("import.form.source_stated");
    pub const RUN: Name = Name::new("import.form.run");
    pub const RAN: Name = Name::new("import.form.ran");
    pub const PLANNED: Name = Name::new("import.form.planned");
    pub const RESCAN_ASKED: Name = Name::new("import.form.rescan_asked");
    pub const RESCANNED: Name = Name::new("import.form.rescanned");
    pub const BATCH_NAMED: Name = Name::new("import.form.batch_named");
    pub const UNDONE: Name = Name::new("import.form.undone");
    pub const READ: Name = Name::new("import.form.read");
    pub const READ_ANSWER: Name = Name::new("import.form.read_answer");
    pub const ARCHIVE_CHECKED: Name = Name::new("import.form.archive_checked");
    pub const OKF_ASKED: Name = Name::new("import.form.okf_asked");
    pub const OKF_WRITTEN: Name = Name::new("import.form.okf_written");
    pub const DESCRIBE_ASKED: Name = Name::new("import.form.describe_asked");
    pub const DESCRIBED: Name = Name::new("import.form.described");
    pub const LIST_ASKED: Name = Name::new("import.form.list_asked");
    pub const LISTED: Name = Name::new("import.form.listed");
    pub const READ_ASKED: Name = Name::new("import.form.read_asked");
    pub const ITEM_READ: Name = Name::new("import.form.item_read");
    pub const SESSION_ASKED: Name = Name::new("import.form.session_asked");
    pub const SESSION_IMPORTED: Name = Name::new("import.form.session_imported");
    pub const FOLDER_DELTA: Name = Name::new("import.form.folder_delta");
    pub const SEARCH_ASKED: Name = Name::new("import.form.search_asked");
    pub const SEARCH_HITS: Name = Name::new("import.form.search_hits");
    pub const REPO_BIND: Name = Name::new("import.form.repo_bind");
    pub const REPO_LIST_ASKED: Name = Name::new("import.form.repo_list_asked");
    pub const REPO_LISTED: Name = Name::new("import.form.repo_listed");
}

/// The kind of export a shipped adapter reads. A new one is added at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Format {
    /// A zip archive of text files (`.txt`, `.md`, `.markdown`): one document for each file, keyed by its path.
    TextFolder,
    /// The `conversations.json` of a ChatGPT export: one document of turns for each thread of a conversation.
    ChatgptExport,
    /// The `conversations.json` of a Claude export.
    ClaudeExport,
    /// One session log of Claude Code (JSON lines).
    ClaudeCodeLog,
    /// One rollout file of Codex (JSON lines).
    CodexRollout,
    /// A transcript a hook handed in (the Copilot or the Cursor form).
    HookTranscript,
    /// A dropped transcript: one document of turns, or a plain document when it does not parse into turns.
    Transcript,
    /// One PDF: text from plain or FlateDecode content streams, with the original bytes.
    Pdf,
    /// One conversation in a provider's wire form (the OpenAI-compatible, the Anthropic messages, the Gemini form):
    /// one document of turns for each thread.
    OpenaiConversation,
    AnthropicConversation,
    GeminiConversation,
    /// A transcript as JSON lines, and a meeting transcript in the pack's JSON form: one document of turns for each
    /// thread.
    JsonlTranscript,
    MeetingTranscript,
    /// A documents export (a corpus with its pages, as JSON): one document for each page, keyed by the page's id.
    DocsExport,
    /// A Slack workspace export as a zip archive: one document of turns for each channel, private channel, group
    /// DM and DM, keyed by the source's id of the conversation.
    SlackExport,
    /// An Antigravity CLI step log (`transcript_full.jsonl`).
    AntigravityLog,
    /// A dump of AG-UI events, one JSON object per line.
    AgUiEvents,
    /// A single-text export. Slack workspaces require the separate `SlackExport` adapter.
    Export(crate::normalized::ExportLayout),
    /// A Git tree as a zip archive: one document per Lean module, keyed by its path.
    LeanCorpusArchive,
    /// A folder a host watches: nothing is handed in as one upload. The host sends what changed with
    /// `import.folder.delta` ([`FolderDelta`]): one document for each file, keyed by its path inside the folder.
    FolderDelta,
}

/// Which adapter reads a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Adapter {
    /// An adapter of this body: it reads an upload of the format.
    Shipped(Format),
    /// Another pack that fills the port `import.source`, by its name.
    Filler(Name),
    /// An adapter of this body, with the rules that route what the source brings: its kinds, its tags, its
    /// project, and what a missing item does. It is how an attach states them: the source then reads as
    /// `Shipped` of the format, and its rules are its own. (A new way to attach is a new variant, at the end:
    /// `Attach` keeps its two fields, and what was written for it reads on.)
    Routed { format: Format, route: SourceRoute },
}

/// `import.upload.put`: a file's bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadPut {
    pub bytes: Vec<u8>,
}

/// What `import.upload.put` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    pub upload: Id,
    pub len: u64,
}

/// `import.upload.discard` and `import.archive.check`: the upload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadNamed {
    pub upload: Id,
}

/// `import.source.attach`: the adapter, and whether the source stays attached for later runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attach {
    pub adapter: Adapter,
    pub standing: bool,
}

/// What happens to the document of an item a complete read of its standing source no longer gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetractMode {
    /// It is archived (never erased) and comes back when the source gives the item again.
    #[default]
    Archive,
    /// It stays readable as it is: the item's row alone says it is gone, when, and with which words.
    Keep,
}

/// A shipped rule set, each the table of a folder mirror that ran outside the vault ([`crate::route`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutePreset {
    /// A folder of memory pages: kinds by the front matter's `type`, tags `memory-mirror`, `type:`, `file:`; a
    /// page that leaves the folder is kept.
    MemoryMirror,
    /// A folder of studies and records: each routed to a project by its name and its first words, tagged
    /// `source:delta-ingest`, `study:`, `kind:`; the rolling drafts of one family are one item.
    DeltaIngest,
}

/// What a test of a rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteField {
    /// The file's name (the last part of the item's id), as written.
    Name,
    /// The file's name and the first characters of its text, in lower case.
    Sniff,
    /// The `type` the item states, or the one its name gives it.
    Type,
    /// Each tag the item has so far.
    Tag,
}

/// How a test compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteMatch {
    Contains,
    StartsWith,
    Equals,
    /// A shape of the whole text: `#` a digit, `#+` digits, `?` one character, `*` any run.
    Shape,
}

/// One test: it holds when one of `values` is found in the field (and, with `not`, when none is).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteTest {
    pub field: RouteField,
    pub is: RouteMatch,
    pub values: Vec<String>,
    #[serde(default)]
    pub not: bool,
}

/// One rule: when every test holds, the item gets `tags`, and is of `project` unless an earlier rule said one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteRule {
    pub when: Vec<RouteTest>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// The routing of one source, said at its attach.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRoute {
    /// A shipped rule set; the source's own `rules` are read before its rules.
    #[serde(default)]
    pub preset: Option<RoutePreset>,
    #[serde(default)]
    pub rules: Vec<RouteRule>,
    /// The project of an item no rule routes. `None`: the preset's.
    #[serde(default)]
    pub default_project: Option<String>,
    /// `None`: the preset's, and [`RetractMode::Archive`] without one.
    #[serde(default)]
    pub retract_mode: Option<RetractMode>,
}

/// One file of a folder delta. `id` is its path INSIDE the folder the host watches (`notes/a.md`), never a path of
/// the machine: a delta that holds one is refused whole. Only the id's fingerprint is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderItem {
    pub id: String,
    /// The SHA-256 of the file's bytes, as the host's scan computed it.
    pub sha256: [u8; 32],
    /// The file's bytes. Empty: the file stands unchanged since the delta that landed this `sha256`, and is named
    /// only so that the vault can say it does not hold it (then it is left out, and the host sends it whole).
    pub bytes: Vec<u8>,
    /// When the file was last written, by the machine's clock, in UNIX milliseconds. Never kept.
    pub mtime_ms: i64,
    /// Tags the host made from what it alone sees whole (a hub page's links to this one: `hub:<parent>`).
    #[serde(default)]
    pub tags: Vec<String>,
}

/// `import.folder.delta`: what a host's scan of a watched folder found changed since its last delta, for a source
/// attached with [`Format::FolderDelta`]. New files land, changed ones supersede, and the ids in `deleted` are
/// retracted as the source's [`RetractMode`] says; a file the delta does not name is left as it is. It answers
/// [`Ran`], and its batch is undone as a run's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderDelta {
    pub source: Id,
    pub items: Vec<FolderItem>,
    /// The ids of the files the scan no longer found.
    pub deleted: Vec<String>,
    /// True when the scan read the folder to its end. A delta of a scan that did not retracts NOTHING: a file it
    /// could not see is not a file that is gone.
    pub complete: bool,
}

/// `import.source.detach`, and what attach and detach answer with [`SourceStated`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceNamed {
    pub source: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceState {
    Attached,
    Detached,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceStated {
    pub source: Id,
    pub state: SourceState,
}

/// `import.run`: one run of one source. A shipped adapter consumes `upload` when everything
/// lands. If material stays unlanded, the run keeps eligible uploads ([`Ran::upload_kept`]).
/// A filler is asked for its list and items, and `upload` stays `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub source: Id,
    pub upload: Option<Id>,
    /// The file's name without its extension, for a format whose ids are told apart by it (a session log, a rollout,
    /// a hook transcript, a dropped transcript): the same file handed in again names the same stem.
    pub file_stem: Option<String>,
    /// The caller's word that the file may be taken WITH the bytes this run does not land, where the run cannot
    /// keep it (it also holds an item erased here, or a document that cannot be named as its source). Without it
    /// such a run is refused `import.upload_cannot_be_kept` and writes nothing: no byte goes unasked.
    pub lose_unlanded: bool,
}

/// The counts of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Items the source gave in this run.
    pub seen: u32,
    /// Items that became a new row.
    pub landed: u32,
    /// Items whose content was landed before (or erased here): nothing written.
    pub known: u32,
    /// Items whose content changed: a new version beside the old one, which is archived.
    pub superseded: u32,
    /// Items a complete read of a standing source no longer gave: archived, not erased.
    pub retracted: u32,
    /// Items left out, each with its reason in [`Ran::left_out`].
    pub left_out: u32,
}

/// Why an item was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftOutWhy {
    /// Its bytes do not read as text (or as its format).
    Unreadable,
    /// It is past a bound the Owner set in `import.parse.bounds`.
    PastBound,
    /// The archive check skipped it (a path that leaves the archive, a folder entry is not counted).
    SkippedByArchiveCheck,
    /// A file of a kind the adapter does not read.
    NotRead,
    /// It has no words.
    Empty,
    /// The source gave its id twice in one run: the first stands.
    Twice,
    /// The source names the item's own readers (a conversation's sharing, a filler's `readers`), and this build
    /// has no door that keeps them: it is not landed for everyone at the run's place.
    ReadersNotKept,
}

/// One item left out: its key (never its name or a word of it) and its place in the source's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub item: Id,
    pub ordinal: u32,
    pub why: LeftOutWhy,
}

/// What `import.run` answers: ids, counts and states, never a word of the material.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub batch: Id,
    pub source: Id,
    pub counts: Counts,
    pub left_out: Vec<LeftOut>,
    /// False when the source could not be read to its end: such a run retracts nothing.
    pub complete: bool,
    /// True when the run read an upload and did NOT take it: an item of it was left out, so the file handed in,
    /// the last copy of those bytes, stays until its importer discards it (`import.upload.discard`). A folder of
    /// text files, a Lean corpus and a Slack export are cut by entry (way 1): what stays is an archive of the
    /// left-out entries and shared entries a left-out conversation needs; a woven Slack day keeps the whole file.
    pub upload_kept: bool,
    /// What the decoder of a history saw and did not land, by kind: counted here, never dropped unseen.
    pub not_landed: NotLanded,
    /// The documents the kept upload is written from (way 2, a format whose landed and left-out parts are woven
    /// together): an erase of ANY of them takes the kept file in the same commit, with the bytes of it that never
    /// landed. That is a loss with no copy, said here before it happens. Zero for a file cut by entry (way 1).
    pub upload_erased_with: u32,
    /// True when the run took an upload that held bytes it did not land, on the caller's word (`Run::lose_unlanded`):
    /// the file also held an item erased here (or one whose document cannot be named as its source), and no kept
    /// row may hold such an item's words.
    pub upload_lost: bool,
    /// Of `counts.superseded`, the items whose turns only GREW (the turns that stood are the first turns now, each
    /// the same): their ONE document gained a version, so a reference to one of its turns reads on. The others
    /// (a turn rewritten or taken out, or no turns) landed a new document beside the archived one.
    pub grown: u32,
}

/// What a history's decoder saw and did not land (`CHOICE[tools-not-landed]`): the arguments of tool calls (a
/// send, a run of a command), their results, and everything else it counts (prompts of the system, attachments,
/// bookkeeping lines, lines that do not read). Counts alone. THAT a tool was called, in which turn, is a row of
/// its own (`Read::Found`) while `import.tools.land` is on, as it is by default: inert, with the tool's name and no
/// argument. Off, it is counted here and no row of it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotLanded {
    pub tool_calls: u32,
    pub tool_results: u32,
    pub other: u32,
}

/// What `import.plan` answers: what a run of the same input would do, with nothing written. A filler's item whose
/// listed hash is not known is counted as new or changed without a read of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
    pub counts: Counts,
    pub left_out: Vec<LeftOut>,
    pub complete: bool,
}

/// What one firing of the job `import.rescan` answers: the standing sources another pack fills that it found, and
/// how the run of each ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rescanned {
    pub sources: u32,
    pub ran: u32,
    /// Runs that wait on a held act of the filler.
    pub waiting: u32,
    pub refused: u32,
}

/// `import.batch.undo`: the batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchNamed {
    pub batch: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undone {
    pub batch: Id,
    /// The rows of the batch that were archived.
    pub archived: u32,
    /// The documents the batch grew that a person edited, archived or deleted since: left as he left them, never cut
    /// back (a run grows no document a person edited either). Their items stay the batch's.
    pub kept_edited: Vec<Id>,
}

/// `import.read`: what to read, at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Read {
    Sources,
    /// The batches of one source, or of every source.
    Batches {
        source: Option<Id>,
    },
    /// The items a batch landed, superseded or retracted.
    Items {
        batch: Id,
    },
    /// One document: its text and the stable ids of its segments.
    Document {
        document: Id,
    },
    /// The turns of a document that was landed from turns (a history, a transcript).
    Turns {
        document: Id,
    },
    /// The tool calls found in the history a document was landed from: rows of the import's own, inert.
    Found {
        document: Id,
    },
    /// The exchanges of a document landed from turns: each owner's turn, the person's reply to it and the owner's next
    /// turn (the reply's approval or correction), by the turns' segment ids.
    Pairs {
        document: Id,
    },
    /// The versions of a document landed from turns: each import that only grew it is one more version of the one
    /// document, and version N holds the first `turns` turns of the newest.
    Versions {
        document: Id,
    },
    /// The chunks of one document, in its order: each a row found by its words and its vector.
    Chunks {
        document: Id,
    },
}

/// One tool call found in an imported history: the turn that made it (its place among the document's turns) and
/// the tool's name as the source states it. Nothing of the call's arguments or of its result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundCall {
    pub turn: u32,
    pub tool: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSeen {
    pub source: Id,
    pub adapter: Adapter,
    pub standing: bool,
    pub state: SourceState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatchState {
    Landed,
    Undone,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchSeen {
    pub batch: Id,
    pub source: Id,
    pub by: Id,
    pub at: Moment,
    pub counts: Counts,
    pub complete: bool,
    pub state: BatchState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ItemState {
    /// Its newest version stands (an earlier version it superseded is archived).
    Landed,
    /// Archived: a complete read of its standing source no longer gave it, or its batch was undone.
    Retracted,
    /// Said of an item under an EARLIER batch of its: the version that batch landed was put away by a later
    /// batch's version (archived, not erased).
    Superseded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSeen {
    pub item: Id,
    /// The row it became; `None` once that row is not given to the reader (erased, or out of reach).
    pub document: Option<Id>,
    pub state: ItemState,
    /// The tombstone of an item its source no longer gives: when that was found.
    #[serde(default)]
    pub retracted_at: Option<Moment>,
    /// The hash of the text the item had when it went (BLAKE3, as every content hash of the vault).
    #[serde(default)]
    pub gone_hash: Option<[u8; 32]>,
    /// The SHA-256 of the file the item's newest version landed from, where a host's folder delta gave one.
    #[serde(default)]
    pub sha256: Option<[u8; 32]>,
}

/// One segment of a document's text, with its stable id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentSeen {
    pub id: String,
    pub heading: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSeen {
    pub document: Id,
    pub title: String,
    pub text: String,
    pub segments: Vec<SegmentSeen>,
    /// True when it was landed from turns: `Read::Turns` gives them.
    pub of_turns: bool,
    /// Who imported it and when, by the stamp.
    pub imported_by: Id,
    pub imported_at: Moment,
    /// Its tags: its front matter's, its host's and its source's rules'.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The project it is routed to, by name.
    #[serde(default)]
    pub project: Option<String>,
    /// Its kind: the `type` its front matter states, as its source's rules map it.
    #[serde(default)]
    pub note_type: Option<String>,
}

/// One chunk of a document: a row of its own (`import.chunk`), found by its words and by its vector. `segment` is
/// `{hash of its text}:{occurrence}`: a chunk whose words did not change is the same row in the next version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkSeen {
    pub chunk: Id,
    pub document: Id,
    pub segment: String,
    /// The heading the chunk stands under, as written; empty before the first heading.
    pub heading: String,
    pub text: String,
    /// Its place among the document's chunks.
    pub order: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunksSeen {
    pub document: Id,
    pub chunks: Vec<ChunkSeen>,
}

/// `import.search`: the words to find among the chunks and documents at the call's place, by the core's own index
/// (its words, and its vectors where an embedder is bound).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchAsked {
    pub query: String,
    /// Only what is routed to this project (by name, as `import.project` holds it).
    #[serde(default)]
    pub project: Option<String>,
    /// Only what carries this tag.
    #[serde(default)]
    pub tag: Option<String>,
    /// The most hits answered; 0 is 10.
    #[serde(default)]
    pub limit: u32,
}

/// One hit: a chunk of a document, or (`chunk: None`) a document found by its whole text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub document: Id,
    pub chunk: Option<Id>,
    pub title: String,
    pub heading: String,
    pub project: Option<String>,
    pub score: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHits {
    pub hits: Vec<SearchHit>,
}

/// `import.repo.bind`: a project's repository, by NAME alone. The call's place is the project's own. The name is
/// the one the Git organ serves the repository under; where its files are on a machine is that machine's to know
/// and is never a word of the vault: a name with `/`, `\` or `..` in it is refused. It answers the binding as it
/// stands (the name without a trailing `.git`), and `import.repo.list` lists the same form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoBind {
    pub project: Id,
    pub repo_name: String,
    pub read_only: bool,
}

/// `import.repo.list`: no argument; the bindings inside the call's place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoListAsked {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoListed {
    pub bindings: Vec<RepoBind>,
}

/// One turn as the source stated it: who spoke and when are the SOURCE's words, not the stamp's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// The speaker as the source names them (a role, a name, a member's id of the source).
    pub speaker: String,
    /// The stated time, in UNIX milliseconds, when the source gives one.
    pub at_ms: Option<i64>,
    pub text: String,
    /// The model that wrote the turn, when the source states one. Kept beside the document (its side list), never in
    /// its text or its bytes: a document landed before keeps its version, and reads `None` until a run states it.
    #[serde(default)]
    pub model: Option<String>,
    /// The turn's stable segment id: the item and the turn's place among its turns. A pair names turns by it.
    #[serde(default)]
    pub segment: String,
}

/// One exchange of a history: an owner's turn, the person's reply to it (the last turn of the person's before the
/// owner speaks again) and the owner's next turn, by segment ids. `model` is the reply's, when the source stated it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub asked: String,
    pub said: String,
    /// The owner's next turn after the reply: the signal of an approval or a correction. `None` at the end.
    pub next: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairsSeen {
    pub document: Id,
    pub pairs: Vec<Pair>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnsSeen {
    pub document: Id,
    pub turns: Vec<Turn>,
    pub imported_by: Id,
    pub imported_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Sources(Vec<SourceSeen>),
    Batches(Vec<BatchSeen>),
    Items(Vec<ItemSeen>),
    Document(DocumentSeen),
    Turns(TurnsSeen),
    Found(Vec<FoundCall>),
    Pairs(PairsSeen),
    Versions(VersionsSeen),
    Chunks(ChunksSeen),
}

/// One version of a document landed from turns: its number (1 for the first), the batch that landed it (`None` for a
/// first version landed before versions were kept) and how many turns it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSeen {
    pub version: u32,
    pub batch: Option<Id>,
    pub turns: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionsSeen {
    pub document: Id,
    pub versions: Vec<VersionSeen>,
}

/// What `import.archive.check` answers: the number of readable and skipped entries.
/// Refusals include `import.unsafe_archive`, `import.not_an_archive`, `import.archive_entries_over`
/// and `import.export_unreadable`, as well as upload access refusals such as `import.no_such_upload`
/// and `import.not_the_importers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveChecked {
    pub entries: u32,
    pub skipped: u32,
}

/// `import.okf.write`: no argument; the bundle is cut from what the caller's view gives at the call's place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OkfAsked {}

/// What `import.okf.write` answers: how many rows became concepts, and the bundle, one zip archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OkfWritten {
    pub concepts: u32,
    pub bundle: Vec<u8>,
}

// ---- the port `import.source` (a pack that fills it declares one entry for each operation) ----

/// `describe`: the source that is being attached (see [`ListAsked::source`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescribeAsked {
    pub source: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    /// The formats it reads, in its own words.
    pub formats: Vec<String>,
    /// Whether the source names its own readers.
    pub names_its_readers: bool,
    /// Whether it can stay attached.
    pub can_stay_attached: bool,
    /// What the source's terms say about an export, in one plain line; the import refuses nothing for it.
    pub terms: String,
}

/// `list`: items from a cursor (`None`: from the start).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListAsked {
    pub cursor: Option<Vec<u8>>,
    /// The import's id of the attached source this request is for (what `import.source.attach` answered): a
    /// filler that holds more than one folder or drive tells them apart by it, in a row of its own. Two sources
    /// of one filler at one place are two streams, not one stream landed twice.
    pub source: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemListed {
    /// The source's own id of the item.
    pub id: String,
    /// The hash of its content, as the source computes it (32 bytes; any stable hash).
    pub hash: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub items: Vec<ItemListed>,
    /// The cursor of the next page; `None` at the end.
    pub next: Option<Vec<u8>>,
    /// False when the source could not be listed to its end.
    pub complete: bool,
}

/// `read`: one item by the source's own id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAsked {
    pub id: String,
    /// The attached source the item is read for (see [`ListAsked::source`]).
    pub source: Id,
}

/// One turn as a filler hands it: the port's form since the port was offered (three fields, in this order). The
/// model that wrote a turn travels beside the turns ([`ItemContent::TurnsAndModels`]), never inside this form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTurn {
    pub speaker: String,
    pub at_ms: Option<i64>,
    pub text: String,
}

/// What an item is. A new variant is added at the end: a filler that encodes an earlier form still reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemContent {
    /// A document: its text and its original bytes.
    Document { text: String, original: Vec<u8> },
    /// Turns with their stated speakers and times.
    Turns(Vec<SourceTurn>),
    /// Turns, and the model that wrote each turn whose source states it: (the turn's place among `turns`, model).
    TurnsAndModels {
        turns: Vec<SourceTurn>,
        models: Vec<(u32, String)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRead {
    pub id: String,
    pub title: String,
    pub content: ItemContent,
    /// The source's own readers of the item, as the source names them; empty when it names none.
    pub readers: Vec<String>,
}

// ---- `import.session`: whole coding-agent session ingest --------------------------------------

/// `import.session`: one session log (whole or one piece) from a coding agent harness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionAsked {
    pub harness: String,
    pub native: String,
    #[serde(default)]
    pub parent: Option<String>,
    pub bytes: Vec<u8>,
    #[serde(default)]
    pub room: Option<String>,
    #[serde(default)]
    pub turn: Option<String>,
    #[serde(default)]
    pub snapshot: Option<String>,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub total: Option<u64>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub task: Option<String>,
    #[serde(default)]
    pub task_type_revision: Option<String>,
    #[serde(default)]
    pub attempt: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
    #[serde(default)]
    pub call: Option<String>,
}

/// What `import.session` answers: `{session, added}` when a snapshot landed (or replayed), or
/// `{next}` acknowledging the next byte offset of a piecewise upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionImported {
    pub session: Option<Id>,
    pub added: Option<u64>,
    pub next: Option<u64>,
}

impl SessionImported {
    pub fn landed(session: Id, added: u64) -> Self {
        Self {
            session: Some(session),
            added: Some(added),
            next: None,
        }
    }

    pub fn piece_next(next: u64) -> Self {
        Self {
            session: None,
            added: None,
            next: Some(next),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SessionImportedWire {
    #[serde(default)]
    session: Option<Id>,
    #[serde(default)]
    added: Option<u64>,
    #[serde(default)]
    next: Option<u64>,
}

impl Serialize for SessionImported {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            use serde::ser::SerializeMap;
            let count = usize::from(self.session.is_some())
                + usize::from(self.added.is_some())
                + usize::from(self.next.is_some());
            let mut map = serializer.serialize_map(Some(count))?;
            if let Some(session) = &self.session {
                map.serialize_entry("session", session)?;
            }
            if let Some(added) = &self.added {
                map.serialize_entry("added", added)?;
            }
            if let Some(next) = &self.next {
                map.serialize_entry("next", next)?;
            }
            map.end()
        } else {
            SessionImportedWire {
                session: self.session,
                added: self.added,
                next: self.next,
            }
            .serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for SessionImported {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = SessionImportedWire::deserialize(deserializer)?;
        Ok(Self {
            session: wire.session,
            added: wire.added,
            next: wire.next,
        })
    }
}

/// Walks every form this pack's declaration names, once each, with its Rust type.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<UploadPut>(names::UPLOAD_PUT);
    w.form::<Uploaded>(names::UPLOADED);
    w.form::<UploadNamed>(names::UPLOAD_NAMED);
    w.form::<Attach>(names::ATTACH);
    w.form::<SourceNamed>(names::SOURCE_NAMED);
    w.form::<SourceStated>(names::SOURCE_STATED);
    w.form::<Run>(names::RUN);
    w.form::<Ran>(names::RAN);
    w.form::<Planned>(names::PLANNED);
    w.form::<()>(names::RESCAN_ASKED);
    w.form::<Rescanned>(names::RESCANNED);
    w.form::<BatchNamed>(names::BATCH_NAMED);
    w.form::<Undone>(names::UNDONE);
    w.form::<Read>(names::READ);
    w.form::<ReadAnswer>(names::READ_ANSWER);
    w.form::<ArchiveChecked>(names::ARCHIVE_CHECKED);
    w.form::<OkfAsked>(names::OKF_ASKED);
    w.form::<OkfWritten>(names::OKF_WRITTEN);
    w.form::<DescribeAsked>(names::DESCRIBE_ASKED);
    w.form::<Described>(names::DESCRIBED);
    w.form::<ListAsked>(names::LIST_ASKED);
    w.form::<Listed>(names::LISTED);
    w.form::<ReadAsked>(names::READ_ASKED);
    w.form::<ItemRead>(names::ITEM_READ);
    w.form::<SessionAsked>(names::SESSION_ASKED);
    w.form::<SessionImported>(names::SESSION_IMPORTED);
    w.form::<FolderDelta>(names::FOLDER_DELTA);
    w.form::<SearchAsked>(names::SEARCH_ASKED);
    w.form::<SearchHits>(names::SEARCH_HITS);
    w.form::<RepoBind>(names::REPO_BIND);
    w.form::<RepoListAsked>(names::REPO_LIST_ASKED);
    w.form::<RepoListed>(names::REPO_LISTED);
}
