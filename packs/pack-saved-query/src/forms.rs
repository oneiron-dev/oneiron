//! The forms of the pack: every verb's input and output, and the stored rows. Values are postcard; a stored row of
//! the pack's own table is written by name (`Draft::in_form`) so a field can be added later with a default.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration names them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const PUT_ARGS: Name = Name::new("savedquery.form.put_args");
    pub const PUT_ANSWER: Name = Name::new("savedquery.form.put_answer");
    pub const QUERY_REF: Name = Name::new("savedquery.form.query_ref");
    pub const STATE_ARGS: Name = Name::new("savedquery.form.state_args");
    pub const STATE_ANSWER: Name = Name::new("savedquery.form.state_answer");
    pub const QUERY_VIEW: Name = Name::new("savedquery.form.query_view");
    pub const EVALUATE_ARGS: Name = Name::new("savedquery.form.evaluate_args");
    pub const EVALUATE_ANSWER: Name = Name::new("savedquery.form.evaluate_answer");
    pub const VERDICTS_ARGS: Name = Name::new("savedquery.form.verdicts_args");
    pub const VERDICTS: Name = Name::new("savedquery.form.verdicts");
    pub const CHANGES_ARGS: Name = Name::new("savedquery.form.changes_args");
    pub const CHANGES: Name = Name::new("savedquery.form.changes");
    pub const HEALTH: Name = Name::new("savedquery.form.health");
    pub const SWEEP_ARGS: Name = Name::new("savedquery.form.sweep_args");
    pub const WATCH_ARGS: Name = Name::new("savedquery.form.watch_args");
    pub const WATCH_LIST_ARGS: Name = Name::new("savedquery.form.watch_list_args");
    pub const WATCH_ANSWER: Name = Name::new("savedquery.form.watch_answer");
    pub const WATCHES: Name = Name::new("savedquery.form.watches");
}

/// A query's life (old `SavedQueryLifecycle`). Only an active query is evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueryState {
    Active,
    /// Paused by its owner, or by the pack when the query names a kind nobody declares (SQ-3).
    Paused,
    /// The sweep could not read the query as its owner.
    Disabled,
    /// Archived: its verdicts, changes and sweep are gone. One way.
    Archived,
}

/// How a query decides an entity that passed its hard filter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Matcher {
    /// A second hard expression in the filter's grammar (JSON).
    Hard { expression: String },
    /// Likeness to an example entity, in millionths (need: a vector read of an entity; not built here).
    Likeness { exemplar: Id, minimum_similarity_micros: u32 },
    /// A rubric for a judge: one call of `typed-judgments`' verb per entity (G9).
    Judge { rubric: String, rubric_version: String },
}

/// `savedquery.put`: a new query (`query: None`) or a new version of one (`seen_version`: the version its owner
/// saw; an older one is refused `savedquery.stale_version`). The query sits at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutArgs {
    pub query: Option<Id>,
    pub seen_version: u64,
    pub label: String,
    /// The kind of entity it is asked over (`people.person`, a pack's own).
    pub entity_kind: Name,
    /// The hard filter, in the grammar's JSON (`filter.rs`).
    pub filter: String,
    pub matcher: Matcher,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutAnswer {
    pub query: Id,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryRef {
    pub query: Id,
}

/// `savedquery.pause`, `savedquery.resume`, `savedquery.archive`: the query and the version its owner saw; another
/// one is refused `savedquery.stale_version`, as a put is (old `require_expected_version`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateArgs {
    pub query: Id,
    pub seen_version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateAnswer {
    pub query: Id,
    pub state: QueryState,
    pub version: u64,
}

/// The definition of a query as it is stored in its entity's field `definition` and answered by `savedquery.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryView {
    pub query: Id,
    pub owner: Id,
    pub label: String,
    pub entity_kind: Name,
    pub filter: String,
    pub matcher: Matcher,
    pub version: u64,
    /// The version its owner saw when this one was put (0 for the first).
    pub seen_version: u64,
    pub state: QueryState,
}

/// `savedquery.evaluate`: one entity, or a page after a cursor, now. `version`: the version the caller read; an
/// older one is refused `savedquery.stale_version` (0: the version in force).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluateArgs {
    pub query: Id,
    pub version: u64,
    pub entity: Option<Id>,
    pub after: Option<Id>,
}

/// What an evaluation or a sweep did: counts and a cursor, never words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluateAnswer {
    pub evaluated: u32,
    /// Answered from a kept verdict: the same evidence is not judged twice (SQ-I3).
    pub kept: u32,
    /// New verdicts written.
    pub written: u32,
    /// A dependency the reader may not read: no verdict used, none written (SQ-I4).
    pub undecided: u32,
    pub entered: u32,
    pub left: u32,
    /// The last entity of a full page; `None`: the place was read to its end.
    pub next: Option<Id>,
}

/// The most rows one call reads of a table: a ceiling in code that no Setting lifts and no caller's limit passes
/// (rule 5: it keeps the process alive, it is no policy). A `limit` of 0 asks for this many.
pub const PAGE_ROWS_CEILING: usize = 4096;

/// The judge's envelope kept with a verdict: which rubric and model decided. `// NAMES[typed-judgments]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeEnvelope {
    pub rubric_version: String,
    pub judgment: Id,
}

/// A kept verdict (the stored row of `savedquery.verdict`, and what `savedquery.verdicts` answers).
/// Key: table `savedquery.verdict`, bytes `<query id, stored><entity id, stored>/<evidence, stored>`: the three the
/// brief names. The verdict in force for a pair is the one keyed by the evidence as it stands now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub query: Id,
    pub entity: Id,
    pub version: u64,
    /// The query's version at which a sweep last compared this pair's answer with its membership; a verdict that
    /// `savedquery.evaluate` writes carries on the one of the verdict it replaces. The cause of a later change
    /// ("definition" or "data") is read from it and from the last change's version.
    pub settled_version: u64,
    /// The fingerprint of the evidence it was worked out from (purpose `savedquery.evidence`).
    pub evidence: Id,
    pub matched: bool,
    /// Why, cut at `savedquery.verdict.why_max_bytes`.
    pub why: String,
    /// `None` for a hard matcher. (A plain field: this form is also a postcard answer, which skips nothing.)
    pub judge: Option<JudgeEnvelope>,
}

/// `after`: the entity and the evidence of the last verdict read (a pair may hold more than one verdict in a
/// reader's view). `limit`: 0 asks for `PAGE_ROWS_CEILING`; more is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictsArgs {
    pub query: Id,
    pub after: Option<(Id, Id)>,
    pub limit: u32,
}

/// The direction of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transition {
    Entered,
    Left,
}

/// Why it changed (old `MembershipCause`, a closed set).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// The entity's own evidence moved.
    Data,
    /// The reader's reach moved.
    Scope,
    /// The query's definition moved (a new version).
    Definition,
}

/// A change of membership: the stored row of `savedquery.change`, the kind `crm` hears.
/// Key: table `savedquery.change`, bytes `<query id, stored><entity id, stored>/<epoch, 8 bytes big-endian>`.
/// `id` is `Id::of(savedquery.change, [query stored, entity stored, epoch big-endian])`: a repeat is one row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub id: Id,
    pub query: Id,
    pub entity: Id,
    /// 1, 2, ... for each (query, entity); a re-entry after "left" is a new epoch, never the old one again.
    pub epoch: u64,
    pub transition: Transition,
    pub cause: Cause,
    /// The query's version it was worked out at.
    pub version: u64,
    /// When it was detected (the act's moment, milliseconds).
    pub detected_at: u64,
    /// For an "entered": every row it was decided by since it was written (the entity and its claim and edge rows;
    /// ids, levels and places, no word). The "left" that ends it names each of them as a source, so it is read by
    /// no one the "entered" was hidden from. Empty for a "left". (A plain field, as `Verdict::judge`: this form is
    /// also a postcard answer, which skips nothing, and a stored row is read back only as the one way it is written.)
    pub decided_by: Vec<DecidedBy>,
}

/// A row a verdict or a change was decided by, as a source's mark keeps it: its key, its sensitivity level, its place.
pub type DecidedBy = (RowKey, u8, Place);

/// The stored row of `savedquery.epoch`: the highest epoch a pair ever took, so a re-entry never takes one again.
/// Key: table `savedquery.epoch`, bytes `<query id, stored><entity id, stored>/epoch`. Ids and a number, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Epoch {
    pub highest: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesArgs {
    pub query: Id,
    /// Only the changes of one entity; `None`: every one.
    pub entity: Option<Id>,
    /// The entity and the epoch of the last change read.
    pub after: Option<(Id, u64)>,
    /// 0 asks for `PAGE_ROWS_CEILING`; more is refused.
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub state: QueryState,
    pub version: u64,
    pub verdicts: u32,
    pub members: u32,
    pub changes: u32,
}

/// The input of the sweep called by hand: the query (a firing reads the armed row instead).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepArgs {
    pub query: Id,
    pub version: u64,
    pub after: Option<Id>,
}

/// A watch on one row: the smallest standing question, "it changed".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchArgs {
    pub row: RowKey,
}

/// `savedquery.watch.list`: nothing to say; the list is the caller's own, cut to the call's place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchListArgs {}

/// The stored row of `savedquery.watch`, and what `savedquery.watch.list` answers: the row's write it last saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    pub watcher: Id,
    pub row: RowKey,
    pub on: bool,
    /// The row's version (`Row::version`) when the watch was set; `changed` is true when the row stands at another.
    /// A set over a watch that is on keeps it; a set after a clear watches from the row as it stands then.
    pub seen_version: Id,
    #[serde(default)]
    pub changed: bool,
}

/// The definition as it is stored in the query entity's field `definition` (hex of postcard); the entity's label is
/// the query's label and its id the query's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredDefinition {
    pub owner: Id,
    /// The bytes the entity's id was made from (Memory's id of the kind and this origin): a new version rewrites it.
    pub origin: Vec<u8>,
    pub entity_kind: Name,
    pub filter: String,
    pub matcher: Matcher,
    pub version: u64,
    pub seen_version: u64,
    pub state: QueryState,
}
