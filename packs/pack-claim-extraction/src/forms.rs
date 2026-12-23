//! The pack's input and output forms (postcard, fields in the order written, enum variants numbered from 0 in the
//! order written) and the stored form of its own table's row. The core never reads them; their names in the
//! declaration are [`names`]. `Id` is the core's fingerprint; a row's version is the `Id` of its stored bytes.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CANDIDATES_ASKED: Name = Name::new("extract.form.candidates_asked");
    pub const CANDIDATES_FOUND: Name = Name::new("extract.form.candidates_found");
    pub const SCREEN_ASKED: Name = Name::new("extract.form.screen_asked");
    pub const SCREENED: Name = Name::new("extract.form.screened");
    pub const PHRASE_ASKED: Name = Name::new("extract.form.phrase_asked");
    pub const PHRASE_READ: Name = Name::new("extract.form.phrase_read");
    pub const OWED_PAGE_ASKED: Name = Name::new("extract.form.owed_page_asked");
    pub const OWED_PAGE: Name = Name::new("extract.form.owed_page");
    pub const SPANS_NAMED: Name = Name::new("extract.form.spans_named");
    pub const SPANS_CHANGED: Name = Name::new("extract.form.spans_changed");
    pub const HINTS_ASKED: Name = Name::new("extract.form.hints_asked");
    pub const HINTS_CHANGED: Name = Name::new("extract.form.hints_changed");
    pub const HINT_NAMED: Name = Name::new("extract.form.hint_named");
    pub const HEARD: Name = Name::new("extract.form.heard");
    pub const SWEPT: Name = Name::new("extract.form.swept");
    pub const OWED_ROW: Name = Name::new("extract.form.owed_row");
}

/// A row of source content at the version the caller read it (`Row::version()`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceAt {
    pub key: RowKey,
    pub version: Id,
}

/// `extract.candidates`: the rows to read. Each is a turn of talk (its messages, its saved tags) or an entity with a
/// text document (a note, a document's segment). No text and no value of the caller's own is taken (#8567): every
/// passage is read from the row through the caller's view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidatesAsked {
    pub sources: Vec<SourceAt>,
}

/// Who said the words a candidate rests on, as `extract.speakers` names them.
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

/// Where a candidate came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeFrom {
    /// A saved relation of `tagging`'s observation, mapped by its relation table: no model.
    SavedTags,
    /// A reading by the extractor's model.
    Model,
}

/// A byte range of a row's text, half open, on character boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ByteSpan {
    pub start: u32,
    pub end: u32,
}

/// The subject of a candidate: an entity of the vault, or a thing the passage names by its words, of the kind the
/// tag label map gives (`person`, `place`, ...): Memory mints it or entity resolution finds it.
// NAMES[memory-consolidation]: the candidate form is that pack's (brief, section 8); it has no names yet, so this
// is the form the brief's section 1 gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subject {
    Entity { entity: RowKey },
    Named { kind: String, name: String },
}

/// One candidate: subject, predicate, value, confidence, the passage, and its exact quote. Never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// The row the words were read from, at the version read: the source a claim of it must name.
    pub source: SourceAt,
    /// The source row's own place: a candidate never names a wider one.
    pub place: Place,
    /// The message (for a turn) or the entity (for a document) whose text the passage and quote index.
    pub text_row: RowKey,
    pub passage: ByteSpan,
    /// The quote, found exactly once in the passage (CHOICE[EXTR-8]).
    pub quote: ByteSpan,
    /// The quote was found only after whitespace was folded: the weaker path.
    pub whitespace_folded: bool,
    pub subject: Subject,
    pub predicate: String,
    pub value: String,
    /// 0 to 1000 (per mille).
    pub confidence: u16,
    pub speaker: Speaker,
    /// The words are a counterparty's or came in with an imported conversation: the candidate is imported, never the
    /// reader's own belief.
    pub imported: bool,
    pub made_from: MadeFrom,
    /// Questions a claim of it would answer (CHOICE[EXTR-1]: carried, not stored).
    pub hints: Vec<String>,
    /// EVERY quote the candidate cites, each in its text row at the version read (the first is `text_row` and
    /// `quote`): settlement checks each against the live row before it mints. All share the candidate's `place`.
    pub evidence: Vec<Cited>,
    /// Every row that witnesses the subject the candidate names (a declared person's sources; for saved tags the
    /// head mention's message), at the version read, at the same place.
    pub witnesses: Vec<SourceAt>,
}

/// One quote a candidate cites: its text row at the version read, and the quote's bytes in that row's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cited {
    pub text: SourceAt,
    pub quote: ByteSpan,
    pub whitespace_folded: bool,
}

/// Why a source asked gave no candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnreadWhy {
    /// The row is not shown to the reader, or not there: alike.
    NotShown,
    /// The row's version is not the one asked (`extract.source_moved`).
    SourceMoved,
    /// Not answered since the reading by a model (a row with no tags is read, or `NotRead`); kept so that the numbers
    /// of the variants after it stay as published.
    NoTags,
    /// The row is of a kind the pack does not read.
    NotEligible,
    /// Every piece of its text is of a speaker `extract.speakers` does not admit (not set, it admits every one).
    SpeakerNotAdmitted,
    /// No saved tags, and no reading by a model was served (no offer bound, a refusal, a reply outside its contract).
    NotRead,
    /// The turn names a message that does not name that turn back, or that lies outside the turn's place: nothing of
    /// the turn is read (added at the end: the numbers before it stay as published).
    NotOfTheTurn,
    /// No saved tags, and the words are not public: no route is proved allowed for them (G109), so no model is
    /// handed them and nothing leaves.
    RouteNotProved,
}

/// Why one relation of a source's saved tags gave no candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftOutWhy {
    /// The quote is not in its passage (`extract.quote_not_found`).
    QuoteNotFound,
    /// The quote is in its passage more than once (`extract.quote_twice`).
    QuoteTwice,
    /// The relation's label maps to no predicate in the relation map in force.
    Unmapped,
    /// The head mention's label names no kind of thing in the label map in force.
    NoSubject,
    /// The head and the tail sit in two messages, or a span is not on the message's text.
    Unplaced,
    /// The candidate names no predicate (or an empty one) or no value: a model's reply, or a relation map that maps
    /// a label to an empty predicate.
    Unstated,
    /// Its quotes and the rows that witness its subject do not all lie at one place (added at the end).
    MixedPlaces,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub source: SourceAt,
    pub why: LeftOutWhy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    pub source: SourceAt,
    pub why: UnreadWhy,
}

/// `extract.candidates`'s answer (`answer_not_kept`: it carries words).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CandidatesFound {
    pub candidates: Vec<Candidate>,
    pub unread: Vec<Unread>,
    pub left_out: Vec<LeftOut>,
}

/// `extract.screen`: the cheap score of one text alone. `known` are names already known at the place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenAsked {
    pub text: String,
    pub speaker: Speaker,
    pub known: Vec<String>,
}

/// The screen's verdict: score and each feature per mille, and whether it clears `extract.screen.floor`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screened {
    pub score: u16,
    pub features: Vec<(String, u16)>,
    pub clears_floor: bool,
    pub estimated_tokens: u64,
}

/// `extract.phrase.read`: one temporal phrase ("last week", "3 days ago") and the reference it resolves against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhraseAsked {
    pub phrase: String,
    /// Unix seconds; `None`: the act's own moment.
    pub now: Option<u64>,
    /// Seconds east of UTC, at most 18 hours either way.
    pub utc_offset_secs: i32,
    /// First day of the week, 0 = Monday to 6 = Sunday.
    pub week_start: u8,
}

/// The phrase's inclusive range in Unix seconds, or why it reads as none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhraseRead {
    Range { start: u64, end: u64 },
    /// Not exactly one phrase the reader resolves (its words, lowercased).
    Unsupported { expression: String },
    Empty,
}

/// `extract.owed.page`: the work list, best first, from after the last key of the page before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwedPageAsked {
    /// `None`: every state; else only rows in this state.
    pub state: Option<OwedState>,
    pub after: Option<RowKey>,
    pub limit: u32,
}

/// The state of a span in the owed list. A skip is not final (CHOICE[EXTR-3]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OwedState {
    Owed,
    /// Read at the version in its row.
    Read,
    /// Under the floor in force; listed still. An imported turn never is.
    Skipped,
}

/// One span of the work list: the source row's key, ids and numbers only (no text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwedSeen {
    pub row: RowKey,
    pub source: SourceAt,
    pub state: OwedState,
    pub score: u16,
    /// The screen's five axes per mille, then the sieve's flags as counts (`rule.dates`, `rule.names`), then `import`
    /// on an imported turn.
    pub features: Vec<(String, u16)>,
    /// The floor in force at this read.
    pub floor: u16,
    pub scored_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwedPage {
    pub spans: Vec<OwedSeen>,
    /// The key to hand as `after` for the next page; `None`: the last page.
    pub next: Option<RowKey>,
}

/// `extract.owed.done` and `extract.owed.reopen`: the spans by their source at a version. `key` may also be the key of
/// the span's owed row ([`OwedSeen::row`]), with the source's version: the mark then holds for the texts that row was
/// scored from and no others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpansNamed {
    pub spans: Vec<SourceAt>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpansChanged {
    pub changed: u32,
    pub unchanged: u32,
}

/// `extract.hint.put`: a landed claim's key and its questions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintsAsked {
    pub claim: RowKey,
    pub hints: Vec<String>,
}

/// `extract.hint.drop`: a landed claim's key and ONE of its hint records, by key (as `HintsChanged.made` gave it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintNamed {
    pub claim: RowKey,
    pub hint: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintsChanged {
    pub changed: u32,
    pub unchanged: u32,
    /// The hint records this very act wrote (`extract.hint.put`; empty for a drop).
    pub made: Vec<RowKey>,
}

/// The sweep's answer: rows scored, and rows it left as they were.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swept {
    pub scored: u32,
    pub unchanged: u32,
}

/// The stored row of `extract.owed`, keyed by the source's key bytes then `/owed`; ids and numbers only. Its state
/// is not stored: it is `Read` when `read` is the source's version, else `Owed` or `Skipped` against the floor in
/// force at the read (a lower floor makes a skipped span owed again at once; CHOICE[EXTR-3]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwedRow {
    pub source: SourceAt,
    pub score: u16,
    /// The screen's five axes per mille, then the sieve's flags as counts (`rule.dates`, `rule.names`): rules flag
    /// and do not judge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<(String, u16)>,
    pub scored_at: Moment,
    /// The version it was marked read at by `extract.owed.done`; `None`: not read.
    pub read: Option<Id>,
    /// Every text row that was scored (a turn's messages; a note is its own source), at the version scored and with
    /// the fingerprint of its text as read: each is a source of this row, and a read mark stands only while each
    /// still SAYS what was read (an edit by `memory.edit_document` moves no version).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scored_from: Vec<TextRead>,
    /// Written by an earlier build (when its recheck last looked at the row); no longer written or read, and kept so
    /// that a row which holds it still reads in its canonical form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<Moment>,
}

/// The body of the `extract.recheck_at` row: the owed key the sweep's last stretch looked at last (its next stretch
/// reads on from there). Written naming that owed row's source: read by its readers, erased with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecheckAt {
    pub after: Vec<u8>,
}

/// The body of an `extract.turn_of` row: the turn a message (named by the row's key, a fingerprint; an imported
/// message by its own key, `body::imported::tie_key`) belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnOf {
    pub turn: RowKey,
}

/// One text row an owed row was scored from: its key, its version, and the fingerprint of its text (a message's
/// folded document) as read. The fingerprint is in no key; `None` (a row stored before it was kept) never matches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextRead {
    pub key: RowKey,
    pub version: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Id>,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): an input is the `args` inside the core's frame, an output the answer's bytes. The sweep
/// hears: its `args` are the core's stretch of heard changes. `OWED_ROW` is a row's form, named by no verb.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<CandidatesAsked>(names::CANDIDATES_ASKED);
    w.form::<CandidatesFound>(names::CANDIDATES_FOUND);
    w.form::<ScreenAsked>(names::SCREEN_ASKED);
    w.form::<Screened>(names::SCREENED);
    w.form::<PhraseAsked>(names::PHRASE_ASKED);
    w.form::<PhraseRead>(names::PHRASE_READ);
    w.form::<OwedPageAsked>(names::OWED_PAGE_ASKED);
    w.form::<OwedPage>(names::OWED_PAGE);
    w.form::<SpansNamed>(names::SPANS_NAMED);
    w.form::<SpansChanged>(names::SPANS_CHANGED);
    w.form::<HintsAsked>(names::HINTS_ASKED);
    w.form::<HintsChanged>(names::HINTS_CHANGED);
    w.form::<HintNamed>(names::HINT_NAMED);
    w.form::<core_pack_api::HeardChanges>(names::HEARD);
    w.form::<Swept>(names::SWEPT);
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
