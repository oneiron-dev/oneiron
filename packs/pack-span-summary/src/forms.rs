//! The pack's input and output forms (postcard, fields in the order written, enum variants numbered from 0 in the
//! order written), and the stored form of its own table's row. The core never reads them; their names in the
//! declaration are [`names`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const REQUEST_ASKED: Name = Name::new("summary.form.request_asked");
    pub const REQUESTED: Name = Name::new("summary.form.requested");
    pub const SUMMARY_NAMED: Name = Name::new("summary.form.summary_named");
    pub const SUMMARY_READ: Name = Name::new("summary.form.summary_read");
    pub const STATUS: Name = Name::new("summary.form.status");
    pub const COVERS_SHOWN: Name = Name::new("summary.form.covers_shown");
    pub const KEEP_ASKED: Name = Name::new("summary.form.keep_asked");
    pub const EDIT_ASKED: Name = Name::new("summary.form.edit_asked");
    pub const CHANGED: Name = Name::new("summary.form.changed");
    /// The entry of the owed work takes the core's frame of a try (`core_pack_api::WorkTry`), whose bytes are a
    /// [`super::ComposeWork`].
    pub const COMPOSE_TRY: Name = Name::new("summary.form.compose_try");
    pub const COMPOSED: Name = Name::new("summary.form.composed");
}

/// A span, as a caller declares it. It names records by the ids their packs gave them; it carries no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Span {
    /// One session of `talk`: its turns. // NAMES[talk]
    Session { session: Id },
    /// One branch of a conversation of `talk`, up to its head turn. // NAMES[talk]
    Branch { conversation: Id, head: Id },
    /// An arc of sessions: the standing summaries of these sessions for the same purpose, never the arc's own text.
    Arc { sessions: Vec<Id> },
    /// A period: the standing arcs written between the two moments.
    Period { from: Moment, until: Moment },
    /// A set of notes of `notes`, by the ids of their entities. // NAMES[notes]
    Notes { notes: Vec<Id> },
}

/// The kind of a span, the key of `summary.level`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SpanKind {
    Session,
    Branch,
    Arc,
    Period,
    Notes,
}

impl Span {
    pub fn kind(&self) -> SpanKind {
        match self {
            Span::Session { .. } => SpanKind::Session,
            Span::Branch { .. } => SpanKind::Branch,
            Span::Arc { .. } => SpanKind::Arc,
            Span::Period { .. } => SpanKind::Period,
            Span::Notes { .. } => SpanKind::Notes,
        }
    }
}

impl SpanKind {
    /// The word of this kind in `summary.level`'s map.
    pub fn word(self) -> &'static str {
        match self {
            SpanKind::Session => "session",
            SpanKind::Branch => "branch",
            SpanKind::Arc => "arc",
            SpanKind::Period => "period",
            SpanKind::Notes => "notes",
        }
    }
}

/// `summary.request`: the span and a purpose (an open descriptor, not a closed list). No text: arguments that
/// carry more bytes than this form are refused `summary.input_unreadable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestAsked {
    pub span: Span,
    pub purpose: String,
}

/// What `summary.request` answers: ids and states, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Requested {
    /// The span and every cover are as the standing summary read them (`summary.unchanged`).
    Unchanged { summary: Id },
    /// The work `summary.compose` is owed, under this key.
    Owed { summary: Id, work: Id },
    /// The summary was composed and landed in the request's own act (`summary.landed`; CHOICE[SUM-G1]).
    Landed { summary: Id },
}

/// The input of `summary.read`, `summary.status`, `summary.covers` and `summary.withdraw`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryNamed {
    pub summary: Id,
}

/// The state of the last request of a summary, kept in the summary's fields (no payload of the runner).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// Asked, and the work is owed.
    Queued { work: Id },
    /// The last composing landed.
    Landed,
    /// The last request found the summary standing (`summary.unchanged`).
    Unchanged,
    /// The last composing ended with this word.
    Failed { word: Name },
}

/// What `summary.read` answers (a read: its answer is not kept).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryRead {
    pub summary: Id,
    pub purpose: String,
    pub keep: String,
    /// The document as it reads now; `None` before the first landing.
    pub text: Option<String>,
    /// A cover was edited or is gone since the landing.
    pub stale: bool,
    pub state: Option<State>,
    /// A composing's text that waits beside a person's edit.
    pub proposal: Option<String>,
}

/// What `summary.status` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub state: Option<State>,
}

/// One cover: a record whose words were read, and the version read.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Cover {
    pub key: RowKey,
    pub version: Id,
}

/// One cover as `summary.covers` shows it: only a cover the reader may read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverShown {
    pub key: RowKey,
    pub version: Id,
    /// The record stands at the version read.
    pub stands: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoversShown {
    pub covers: Vec<CoverShown>,
}

/// `summary.keep`: the keep line of the summary of this span and purpose (made if none stands).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepAsked {
    pub span: Span,
    pub purpose: String,
    pub keep: String,
}

/// `summary.edit`: a person's text of the summary, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditAsked {
    pub summary: Id,
    pub text: String,
}

/// What `summary.keep`, `summary.edit` and `summary.withdraw` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub summary: Id,
}

/// The bytes of one piece of the owed work `summary.compose`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeWork {
    pub summary: Id,
    pub span: Span,
    pub purpose: String,
    /// The covers as the requester's view gave them: the work reads no record outside this lane.
    pub covers: Vec<Cover>,
}

/// What a try of `summary.compose` answers: ids and states, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Composed {
    pub summary: Id,
    /// The receipt word: `summary.landed`, `summary.unchanged`, or the word the work ended in.
    pub word: Name,
}

/// The stored form of a row of `summary.cover_list` (written by name: a field may be added later).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverList {
    pub covers: Vec<Cover>,
}
