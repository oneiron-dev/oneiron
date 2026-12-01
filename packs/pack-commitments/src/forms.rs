//! The pack's forms: every verb's input and output (postcard, inside the core's frame, fields in the order
//! written), the promise's value (JSON text inside the claim, a closed schema) and the rows of its own tables
//! (the stored form by name). An enum's variants are numbered in the order written, from 0.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration lists them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const MAKE_ARGS: Name = Name::new("commitments.form.make_args");
    pub const MADE: Name = Name::new("commitments.form.made");
    pub const PROMISE_REF: Name = Name::new("commitments.form.promise_ref");
    pub const MOVED: Name = Name::new("commitments.form.moved");
    pub const REPLACE_ARGS: Name = Name::new("commitments.form.replace_args");
    pub const REPLACED: Name = Name::new("commitments.form.replaced");
    pub const KEEP_ARGS: Name = Name::new("commitments.form.keep_args");
    pub const RELEASE_ARGS: Name = Name::new("commitments.form.release_args");
    pub const SETTLED: Name = Name::new("commitments.form.settled");
    pub const LINK_ARGS: Name = Name::new("commitments.form.link_args");
    pub const PROMISE_SEEN: Name = Name::new("commitments.form.promise_seen");
    pub const OCCURRENCES: Name = Name::new("commitments.form.occurrences");
    pub const LEDGER_ARGS: Name = Name::new("commitments.form.ledger_args");
    pub const LEDGER: Name = Name::new("commitments.form.ledger");
    /// The input of a job's firing (the core's frame of the row it is about) and of the entry that hears.
    pub const CORE_FRAME: Name = Name::new("commitments.form.core_frame");
    /// The output of a job's firing: how many rows it wrote.
    pub const COUNT: Name = Name::new("commitments.form.count");
}

/// Who owes: the kind of party and its entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Party {
    pub kind: PartyKind,
    pub entity: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyKind {
    Owner,
    Agent,
    ThirdParty,
}

/// What is promised: a text (not empty, at most `commitments.text_max` bytes) and, if any, a reference to a
/// payload (not empty, at most `commitments.reference_max` bytes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    pub text: String,
    /// Present, even when `null`: the old codec refused a missing key (serde would read a missing `Option` as none).
    #[serde(deserialize_with = "Option::deserialize")]
    pub payload_ref: Option<String>,
}

/// When the promise comes due. Moments and periods in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Schedule {
    /// Once, at `due`.
    Once { due: Moment },
    /// Every `period_ms` from `anchor`: the k-th occurrence's window is `[anchor + k*period, anchor + (k+1)*period)`,
    /// due at its end.
    Interval { period_ms: u64, anchor: Moment },
    /// `count` times in each window, due at the window's end.
    Quota { count: u32, window: QuotaWindow },
    /// A calendar rule in a time zone (refused: `commitments.calendar_rule_not_built`).
    CalendarRule { rule: String, tz: String },
}

/// The period a "count in a period" is counted in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum QuotaWindow {
    /// An ISO week (Monday 00:00 to the next Monday 00:00) in the time zone `tz`.
    IsoWeek { tz: String },
}

/// How strong the promise is. Only a commitment comes due; an intention and a decision come due at no time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    Intention,
    Decision,
    Commitment,
}

/// The state of a promise as its writer stated it, or as a later move of this pack set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stated {
    NotYetOpen,
    Open,
    Kept,
    Released,
    Replaced,
}

/// What the promise was born from: a kind and a reference (not empty, at most `commitments.reference_max` bytes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Birth {
    pub kind: BirthKind,
    pub reference: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BirthKind {
    RunTreeNode,
    Brief,
    SurfaceAction,
    EsignDocument,
}

/// A promise: the claim's value. A closed schema: an unknown, doubled, missing or wrongly typed field is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Promise {
    pub obligor: Party,
    /// To whom it is owed: the counterpart's entity.
    pub counterpart: Id,
    pub content: Content,
    #[serde(deserialize_with = "Option::deserialize")]
    pub schedule: Option<Schedule>,
    pub strength: Strength,
    pub stated: Stated,
    pub birth: Birth,
    /// The lead of THIS promise, in seconds before due (the old payload's `lead_seconds`): `None` reads the key
    /// `commitments.lead`; `Some(0)` commits "coming due" at the due moment.
    #[serde(default)]
    pub lead_seconds: Option<u64>,
}

/// `commitments.make`. `born_from`: the rows the promise's words came from (a turn); an erase of one of them
/// takes the promise and everything of it. `extracted`: found by extraction, so a proposal, not the person's word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeArgs {
    pub promise: Promise,
    pub task: Option<Id>,
    pub born_from: Vec<RowKey>,
    pub extracted: bool,
}

/// The answer of `commitments.make`: the promise's id and its first occurrence's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub promise: Id,
    /// The first occurrence; `None` for a promise stated as not yet open (`commitments.open` makes it).
    pub occurrence: Option<Id>,
}

/// The input of `commitments.open`, `commitments.get` and `commitments.occurrences`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromiseRef {
    pub promise: Id,
}

/// The answer of `commitments.open` and `commitments.link`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub promise: Id,
    pub state: Stated,
    pub task: Option<Id>,
}

/// `commitments.replace`: the promise `promise` is replaced by `with`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplaceArgs {
    pub promise: Id,
    pub with: Promise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replaced {
    pub old: Id,
    pub new: Id,
    pub occurrence: Option<Id>,
}

/// `commitments.keep`: the occurrence was kept, and `reference` is a row the vault holds that shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepArgs {
    pub promise: Id,
    pub occurrence: Id,
    pub reference: Option<RowKey>,
}

/// `commitments.release`: the promise is released. An OPEN promise is released by the call of the one it is owed
/// to, or by a call that names their `word`: a record of Memory's that they wrote and whose field
/// [`crate::FIELD_RELEASES`] holds this promise's id. A promise not yet open was never in force: it needs no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseArgs {
    pub promise: Id,
    pub word: Option<RowKey>,
}

/// The answer of `commitments.keep` and `commitments.release`: the evidence's id (none for a close repeated).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub promise: Id,
    pub occurrence: Option<Id>,
    pub evidence: Option<Id>,
}

/// `commitments.link`: the task that works for the promise (`None`: no task).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkArgs {
    pub promise: Id,
    pub task: Option<Id>,
}

/// The answer of `commitments.get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromiseSeen {
    pub promise: Id,
    pub value: Promise,
    pub state: Stated,
    pub task: Option<Id>,
    pub replaced_by: Option<Id>,
    /// Found by extraction: a proposal.
    pub proposal: bool,
}

/// A phase an occurrence passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Phase {
    ComingDue,
    Due,
    Lapsed,
}

/// One occurrence as `commitments.occurrences` and `commitments.ledger` show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrenceSeen {
    pub occurrence: Id,
    pub ordinal: u32,
    pub from: Moment,
    pub to: Moment,
    pub due: Option<Moment>,
    /// The phases committed for it, in order.
    pub phases: Vec<Phase>,
    /// Kept (evidence stands), released (with its promise), or neither.
    pub kept: bool,
    pub released: bool,
}

/// The answer of `commitments.occurrences`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrences {
    pub promise: Id,
    pub occurrences: Vec<OccurrenceSeen>,
}

/// `commitments.ledger`: what is owed to and by one counterpart (an entity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerArgs {
    pub counterpart: Id,
}

/// One line of the ledger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerLine {
    pub promise: Id,
    pub text: String,
    pub occurrence: OccurrenceSeen,
}

/// The answer of `commitments.ledger`, each list sorted by due time (an occurrence with no due time last).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    /// Promises the counterpart is owed (it is the promise's counterpart).
    pub owed_to: Vec<LedgerLine>,
    /// Promises the counterpart owes (it is the promise's obligor).
    pub owed_by: Vec<LedgerLine>,
}

/// A row of `commitments.occurrence` (stored form by name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrenceRow {
    pub promise: Id,
    pub ordinal: u32,
    pub from: Moment,
    pub to: Moment,
    pub due: Option<Moment>,
    /// The evidence that settled it (kept), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<Id>,
}

/// A row of `commitments.due` (stored form by name): the row other packs hear. Ids, a phase and a moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueRow {
    pub promise: Id,
    pub occurrence: Id,
    pub phase: Phase,
    /// The moment the phase was reached (not the moment it was committed).
    pub at: Moment,
}

/// A row of `commitments.state` (stored form by name): the promise's moves after its birth.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRow {
    pub state: Stated,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<Id>,
    /// The index of the next slot `commitments.project` makes.
    #[serde(default)]
    pub next_slot: u64,
    /// The moment the promise was opened: the anchor of a quota's first week.
    pub opened_at: Moment,
}
