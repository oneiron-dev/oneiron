//! The pack's input and output forms (postcard, fields in the order written, enum variants numbered from 0 in the
//! order written) and the stored forms of its own tables' rows. The core never reads them; their names in the
//! declaration are [`names`]. `Id` is the core's fingerprint; a row's version is the `Id` of its stored bytes.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    /// `()`: no bytes.
    pub const NOTHING: Name = Name::new("consolidate.form.nothing");
    /// The changes the core hands the entry that hears (the core's form; the body reads none of it).
    pub const HEARD: Name = Name::new("consolidate.form.heard");
    pub const COHORTS_ASKED: Name = Name::new("consolidate.form.cohorts_asked");
    pub const COHORTS_FOUND: Name = Name::new("consolidate.form.cohorts_found");
    pub const SETTLE_ASKED: Name = Name::new("consolidate.form.settle_asked");
    pub const SETTLED: Name = Name::new("consolidate.form.settled");
    pub const REVERT_ASKED: Name = Name::new("consolidate.form.revert_asked");
    pub const REVERTED: Name = Name::new("consolidate.form.reverted");
    pub const CONFLICT_PAGE_ASKED: Name = Name::new("consolidate.form.conflict_page_asked");
    pub const CONFLICT_PAGE: Name = Name::new("consolidate.form.conflict_page");
    pub const CONFLICT_SETTLE_ASKED: Name = Name::new("consolidate.form.conflict_settle_asked");
    pub const CONFLICT_SETTLED: Name = Name::new("consolidate.form.conflict_settled");
    pub const DEMOTE_ASKED: Name = Name::new("consolidate.form.demote_asked");
    pub const DEMOTED: Name = Name::new("consolidate.form.demoted");
    pub const CLAIM_NAMED: Name = Name::new("consolidate.form.claim_named");
    pub const ARCHIVE_DONE: Name = Name::new("consolidate.form.archive_done");
    pub const STRENGTH_PAGE_ASKED: Name = Name::new("consolidate.form.strength_page_asked");
    pub const STRENGTH_PAGE: Name = Name::new("consolidate.form.strength_page");
    pub const HEALTH: Name = Name::new("consolidate.form.health");
    pub const UPKEEP_RUN: Name = Name::new("consolidate.form.upkeep_run");
    /// The stored form of a `consolidate.strength` row.
    pub const STRENGTH_ROW: Name = Name::new("consolidate.form.strength_row");
    /// The stored form of a `consolidate.cursor` row.
    pub const CURSOR_ROW: Name = Name::new("consolidate.form.cursor_row");
    /// The stored form of a `consolidate.restored` row.
    pub const RESTORED_ROW: Name = Name::new("consolidate.form.restored_row");
}

// ---- The candidate: the form `extract.candidates` of the pack `extract` answers, field for field. A caller hands
// ---- `consolidate.settle` the candidates it was given, unchanged. (`tests.rs` compares the bytes with that pack's.)

/// A row at the version read: the pinned source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceAt {
    pub key: RowKey,
    pub version: Id,
}

/// Who spoke the words a candidate was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Speaker {
    Person,
    Agent,
    Counterparty,
    System,
    Tool,
    Injected,
    Unknown,
}

/// What made the candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeFrom {
    SavedTags,
    Model,
}

/// UTF-8 bytes of a text row, half open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ByteSpan {
    pub start: u32,
    pub end: u32,
}

/// Whom or what a candidate is about. `Entity`: an entity that stands. `Named`: words only; the round settles no
/// claim about a subject that is no entity yet and names the candidate ([`RefusedWhy::SubjectNotAnEntity`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subject {
    Entity { entity: RowKey },
    Named { kind: String, name: String },
}

/// One more quote a candidate cites, at its row's version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cited {
    pub text: SourceAt,
    pub quote: ByteSpan,
    pub whitespace_folded: bool,
}

/// One candidate: what a source says about a subject, with the pinned source, the passage and the quote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// The row read, at the version read: the source a claim of it names.
    pub source: SourceAt,
    /// The text row's own place; never a wider one.
    pub place: Place,
    /// The row whose text the passage and the quote index.
    pub text_row: RowKey,
    pub passage: ByteSpan,
    /// Found exactly once in the passage.
    pub quote: ByteSpan,
    /// Found only after folding whitespace: the weaker path.
    pub whitespace_folded: bool,
    pub subject: Subject,
    pub predicate: String,
    pub value: String,
    /// 0 to 1000, per mille.
    pub confidence: u16,
    pub speaker: Speaker,
    /// A counterparty's words.
    pub imported: bool,
    pub made_from: MadeFrom,
    pub hints: Vec<String>,
    /// Every quote cited, each at its row's version; the first is `text_row`/`quote`.
    pub evidence: Vec<Cited>,
    /// Every row witnessing the subject, at the version read.
    pub witnesses: Vec<SourceAt>,
}

// ---- `consolidate.settle`

/// The round's input: the candidates, every one inside the call's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettleAsked {
    pub candidates: Vec<Candidate>,
}

/// The round's answer: the round's row (none when nothing landed) and one line per candidate, in input order. Ids,
/// counts and states; never a word of a claim or of a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub round: Option<RowKey>,
    pub items: Vec<ItemSettled>,
}

/// What became of the candidate at `candidate` (its index in the input).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSettled {
    pub candidate: u32,
    pub outcome: ItemOutcome,
}

/// What the vault now believes because of one candidate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemOutcome {
    /// It stood against no head: a new claim.
    NewClaim { claim: RowKey },
    /// Equal to the head: one evidence edge more; the head keeps its author and value.
    Supported { head: RowKey },
    /// Equal to the head from a source the head already counts: nothing more.
    CountedBefore { head: RowKey },
    /// A single-valued head replaced by a candidate from a source trusted at least as much.
    Replaced { head: RowKey, by: RowKey },
    /// The head was stated by a person: it is not closed, and the replacement waits as proposed.
    Proposed { head: RowKey, proposed: RowKey },
    /// It disagrees with a head or with another candidate and no rule decides: a marker, every member kept.
    ConflictOpen { marker: RowKey },
    /// Held and named; its span stays owed.
    Held { why: HeldWhy },
    /// Refused alone and named; the other candidates of the round are not touched by it.
    Refused { why: RefusedWhy },
}

/// Why a candidate was held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeldWhy {
    /// Fewer distinct sources than `consolidate.min_sources`.
    BelowMinSources,
    /// Younger than `consolidate.soak_ms`.
    Soaking,
    /// An observed preference below `consolidate.observed.min_observations` or `.min_sessions`.
    ObservedBelowBar,
    /// Its evidence is a tool's output or an import: it waits for a person at every lane (old admission's rule).
    TaintedEvidence,
}

/// Why a candidate was refused alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefusedWhy {
    /// The caller is not shown the pinned source or the text row (one answer for "not there" and "not shown").
    SourceNotShown,
    /// The pinned source or a cited row is not at the version named (`consolidate.source_moved`).
    SourceMoved,
    /// A quote is not at its span, or not exactly once in its passage (`consolidate.quote_not_found`).
    QuoteNotFound,
    /// The subject is words only: no entity stands for it yet.
    SubjectNotAnEntity,
    /// No predicate, or no value.
    Unstated,
    /// Evidence from a tool, an import or unknown ancestry would replace or widen what a person stated.
    TaintedEvidence,
    /// It depends on a candidate of the same round that was refused.
    DependsOnRefused,
    /// The candidate names a place other than the round's one place (the call's), or its text row or a cited row
    /// stands at another place than the one it names (`consolidate.not_one_place`).
    NotOnePlace,
}

// ---- `consolidate.revert`

/// One item of a round (`item`: its index in the round's answer), or the whole round (`None`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevertAsked {
    pub round: RowKey,
    pub item: Option<u32>,
}

/// What was taken back, and what stayed with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reverted {
    pub reverted: Vec<u32>,
    pub stayed: Vec<ItemStayed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStayed {
    pub item: u32,
    pub why: StayedWhy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StayedWhy {
    /// A later claim rests on what the item wrote.
    LaterClaimRestsOnIt,
    /// A standing resolved answer names the marker the item opened.
    ResolvedAnswerNamesIt,
    /// The item wrote nothing (held or refused).
    WroteNothing,
}

// ---- `consolidate.cohorts`

/// The claims about `subject` (an entity's key) that the caller may read, inside the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortsAsked {
    pub subject: RowKey,
}

/// The groups, in the order of their first claim's key. A proposal: no verdict, and likeness alone closes no claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortsFound {
    pub cohorts: Vec<CohortSeen>,
}

/// One group: claims of one subject, one predicate root and ONE place (never two worlds, relationships or projects).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortSeen {
    pub id: Id,
    pub place: Place,
    /// The claims' keys, in key order.
    pub claims: Vec<RowKey>,
    pub by: CohortBy,
    /// Per mille: 1000 for an exact key; the least likeness inside a group by likeness.
    pub cohesion: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CohortBy {
    /// The same normalized value.
    ExactKey,
    /// Likeness at or above `consolidate.cohort.floor`.
    Likeness,
}

// ---- `consolidate.conflict.page`, `consolidate.conflict.settle`

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictPageAsked {
    /// The claims of this entity's markers; a page goes on from `after`.
    pub subject: RowKey,
    pub after: Option<RowKey>,
    /// 0: the pack's page size (64).
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictPage {
    pub markers: Vec<MarkerSeen>,
    pub next: Option<RowKey>,
}

/// One marker the caller may read: its key, its members (every one shown to the caller), when it was opened, and
/// its latest answer if one stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerSeen {
    pub marker: RowKey,
    pub members: Vec<RowKey>,
    pub opened_at: Moment,
    pub answer: Option<ConflictAnswer>,
}

/// The answer to a marker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictAnswer {
    KeepOne { keep: RowKey },
    KeepBoth,
    Dismissed,
    LeftToAPerson,
}

/// `answer: None`: the question goes to the core's typed decision; with no answer the marker stays open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictSettleAsked {
    pub marker: RowKey,
    pub answer: Option<ConflictAnswer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictSettled {
    pub marker: RowKey,
    /// The appended answer's row; none while the marker stays open.
    pub resolved: Option<RowKey>,
}

// ---- `consolidate.demote`

/// `seen`: the version of the claim's row as the caller saw it (`consolidate.changed_since` when it moved).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoteAsked {
    pub claim: RowKey,
    pub seen: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Demoted {
    pub claim: RowKey,
    pub lever: DemoteLever,
}

/// The levers, least force first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DemoteLever {
    EdgeWeight,
    WeakerConfidence,
    StaleMark,
    Withdraw,
}

// ---- `consolidate.archive`, `consolidate.restore`

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimNamed {
    pub claim: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveDone {
    pub claim: RowKey,
    pub state: ArchiveState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveState {
    Archived,
    Restored,
}

// ---- `consolidate.strength.page`, `consolidate.health`, `consolidate.upkeep`

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrengthPageAsked {
    pub after: Option<RowKey>,
    /// 0: the pack's page size (64).
    pub limit: u32,
    /// Only the claims offered to the archive pass (weak and quiet by the Settings in force).
    pub offered_to_archive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrengthPage {
    pub rows: Vec<StrengthSeen>,
    pub next: Option<RowKey>,
}

/// One strength row the caller may read: numbers only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrengthSeen {
    pub claim: RowKey,
    pub distinct_sources: u32,
    pub sittings_and_speakers: u32,
    pub last_activity: Moment,
    /// The end of a fresh quiet window after a restore.
    pub quiet_until: Option<Moment>,
    /// Per mille, by `consolidate.strength.w`.
    pub score: u16,
    pub offered_to_archive: bool,
}

/// Counts over the claims the caller may read inside the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Health {
    pub believed: u32,
    /// Believed claims written longer ago than `consolidate.archive.quiet_ms`.
    pub quiet: u32,
    pub open_markers: u32,
    pub answered_markers: u32,
    pub strength_rows: u32,
    /// What the upkeep's own job told in its last run, where the caller is shown its cursor: the writes Memory
    /// refused (the cursor stopped before the subject of the first), the word of the first, and the markers it
    /// found due and did not write: zero since the job opens its markers (the field stays so the form reads).
    #[serde(default)]
    pub upkeep_refused: u32,
    #[serde(default)]
    pub upkeep_refused_word: Option<String>,
    #[serde(default)]
    pub markers_owed: u32,
}

/// What one run of the upkeep did: counts and the cursor.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UpkeepRun {
    /// Claims written since the cursor.
    pub claims: u32,
    /// Evidence edges counted for them: the sources they name that the act's view gives.
    pub edges: u32,
    pub strength_rows: u32,
    pub markers_opened: u32,
    pub cursor: Moment,
    /// The writes Memory refused in this run; the cursor stopped before the subject of the first.
    #[serde(default)]
    pub refused: u32,
    /// The word of the first refusal.
    #[serde(default)]
    pub refused_word: Option<String>,
    /// Markers found due that this run did not write: zero since the job opens its markers (the field stays so the
    /// form reads).
    #[serde(default)]
    pub markers_owed: u32,
}

// ---- Stored forms

/// The stored form of a `consolidate.strength` row. Its key: the claim's stored key, then `/strength`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StrengthRow {
    pub distinct_sources: u32,
    pub sittings_and_speakers: u32,
    pub last_activity: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_until: Option<u64>,
    /// The claim's source label and writer class as numbers of this pack's own (no word of the claim).
    pub generated: bool,
}

/// The stored form of a `consolidate.cursor` row: the moment up to which the upkeep counted, what its last run
/// counted, and, while a pass is under way (more claims than one run takes, or a refused write), the key it goes on
/// after and the moment the pass began: the pass's fixed, exclusive cutoff (the cursor moves to that moment when the
/// pass ends, so a claim written meanwhile is counted by the next pass, once). Written by the job alone.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CursorRow {
    pub counted_until: u64,
    pub claims: u32,
    pub edges: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_began: Option<u64>,
    /// What the last run told: the writes Memory refused and the first one's word.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub refused: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_word: Option<String>,
    /// The markers the job found due and did not write: zero since the job opens its markers (the field stays so a
    /// stored cursor reads).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub markers_owed: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The stored form of a `consolidate.restored` row: the moment of the restore. Its key: the claim's stored key, then
/// `/restored`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RestoredRow {
    pub restored_at: u64,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): an input is the `args` inside the core's frame, an output the answer's bytes. The entry
/// that hears is handed the core's stretch of heard changes. The three row forms are named by no verb.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<()>(names::NOTHING);
    w.form::<core_pack_api::HeardChanges>(names::HEARD);
    w.form::<CohortsAsked>(names::COHORTS_ASKED);
    w.form::<CohortsFound>(names::COHORTS_FOUND);
    w.form::<SettleAsked>(names::SETTLE_ASKED);
    w.form::<Settled>(names::SETTLED);
    w.form::<RevertAsked>(names::REVERT_ASKED);
    w.form::<Reverted>(names::REVERTED);
    w.form::<ConflictPageAsked>(names::CONFLICT_PAGE_ASKED);
    w.form::<ConflictPage>(names::CONFLICT_PAGE);
    w.form::<ConflictSettleAsked>(names::CONFLICT_SETTLE_ASKED);
    w.form::<ConflictSettled>(names::CONFLICT_SETTLED);
    w.form::<DemoteAsked>(names::DEMOTE_ASKED);
    w.form::<Demoted>(names::DEMOTED);
    w.form::<ClaimNamed>(names::CLAIM_NAMED);
    w.form::<ArchiveDone>(names::ARCHIVE_DONE);
    w.form::<StrengthPageAsked>(names::STRENGTH_PAGE_ASKED);
    w.form::<StrengthPage>(names::STRENGTH_PAGE);
    w.form::<Health>(names::HEALTH);
    w.form::<UpkeepRun>(names::UPKEEP_RUN);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}
