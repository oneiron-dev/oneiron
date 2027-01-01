//! The forms of a candidate claim, as `extract.candidates` gives it to the pack that settles it, and the forms of
//! `resolve.read` and `resolve.bind_name`, the reads that claim extraction and the settling pack ask of
//! `entity-resolution`. Every other crate that sends or
//! reads one names this crate: `pack-claim-extraction` is the publisher, and no other crate spells a type of it.
//! Postcard, the fields and the cases in the order written here. Both reads are `pack-entity-resolution`'s: that
//! pack publishes their forms here too, beside those of the pack that asks for them.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-claim-extraction` keeps are in [`kinds`]: a pack that hears or reads one names the constant.
//! To name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The kinds of row `claim-extraction` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A span of source content and what is known of its reading: a row of the pack's own table, keyed by the
    /// source's key bytes then `/owed`, written naming the source (read by its readers, erased with it). No text.
    pub const OWED: Name = Name::new("extract.owed");
    /// One question a landed claim would answer: a Record of Memory's, indexed by words, written from the claim
    /// (erased with it). A search aid, never evidence.
    pub const HINT: Name = Name::new("extract.hint");
    /// A tie holds the turn's key, not the message text. Live talk ties use a fingerprint of the message key;
    /// imported ties use the raw message key bytes so the sweep can scan by turn prefix. Both name only the turn
    /// as their source (read by its readers, erased with it). When the message is erased, its turn is scored again
    /// from the messages left.
    pub const TURN_OF: Name = Name::new("extract.turn_of");
    /// Where the sweep's recheck goes on: one row of the pack's own table holding the last owed key looked at,
    /// written naming that owed row's source (read by its readers, erased with it).
    pub const RECHECK_AT: Name = Name::new("extract.recheck_at");
    /// The forks a vault keeps of the extractor's instruction (`EXTRACTOR.md`): a text document with a tree beside it,
    /// written by the pack `documents`.
    pub const TEXT: Name = Name::new("extract.text");
}

/// A row of source content at the version the caller read it (`Row::version()`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceAt {
    pub key: RowKey,
    pub version: Id,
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

/// Where a mention sits: the turn (its row's key), the turn's message (from 0) and the UTF-8 byte offsets in that
/// message, half open, as the tagger's observation gives them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MentionAt {
    pub turn: RowKey,
    pub message: u32,
    pub start: u32,
    pub end: u32,
}

/// What a mention is bound to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Binding {
    /// One entity of Memory.
    Known(EntityId),
    /// Two or more entities, first the one the rungs put first; none is removed by an order.
    Candidates(Vec<EntityId>),
    /// A provisional entity of `entity-resolution`'s (the id of its `resolve.provisional` row).
    Provisional(Id),
}

/// The rung that made a binding, in the old linker's order of the rungs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rung {
    /// The mention's key named an entity (archived ones included).
    ExactKey,
    /// A saved hint of an answered case narrowed the choice.
    Hint,
    /// Names that sound alike.
    SoundsLike,
    /// A role word ("my manager") and its possessor.
    Role,
    /// The public descriptions ordered two or more candidates.
    Vector,
    /// The tagger's link to a mention of an earlier turn.
    Context,
    /// The tagger's link to the turn's speaker or addressee.
    Speaker,
    /// A person's answer, or the late pass.
    Settled,
    /// Nothing named it: a provisional entity was made.
    Minted,
}

/// Whether a link is the lookup's suggestion, a settled binding, or unsure (a question was put, or is due).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkState {
    Suggested,
    Settled,
    Unsure,
}

/// The stored form of `resolve.link`, and what `resolve.read` gives for each link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub mention: MentionAt,
    /// The key of the tagger's observation the link was made from (its source). In a link decided for a reader and
    /// not stored, the key `tag.read` was asked with.
    pub observation: RowKey,
    pub binding: Binding,
    pub rung: Rung,
    /// How sure the rung was, 0.0 to 1.0.
    pub confidence: f32,
    pub state: LinkState,
    /// The link before the last answer (the lookup's, or an earlier answer of a person), kept so that
    /// `resolve.unsettle` goes ONE step back.
    pub before: Option<Earlier>,
    pub at: Moment,
}

/// The decision a settle replaced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Earlier {
    pub binding: Binding,
    pub rung: Rung,
    pub confidence: f32,
    pub state: LinkState,
}

/// `resolve.read`: links of the asked turns, or every link the caller is shown that names an entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    Turns(Vec<RowKey>),
    Entity(EntityId),
}

/// What `resolve.read` gives: each link decided again for the reader (an entity the reader may not read counts as
/// absent). A mention the reader may not read is left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub links: Vec<Link>,
}

/// `resolve.bind_name`: which one entity a name read in pinned sources stands for, at the call's place. `kind` is a
/// kind of entity in full, or the one word `person` for every kind of a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindNameArgs {
    pub kind: String,
    pub name: String,
    /// The rows the name was read in, each at the version it was read. A name with none is bound to nothing.
    pub witnesses: Vec<SourceAt>,
}

/// What a name stands for. Two entities of one name, a name nobody confirmed and a word of role ("my sister") are
/// all `Unresolved`: no answer names candidates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindName {
    Known(EntityId),
    Unresolved,
}

/// What `resolve.bind_name` gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindNameOutput {
    pub bind: BindName,
}

impl Speaker {
    /// The word of this speaker in `extract.speakers`.
    pub const fn word(self) -> &'static str {
        match self {
            Speaker::Person => "person",
            Speaker::Agent => "agent",
            Speaker::Counterparty => "counterparty",
            Speaker::System => "system",
            Speaker::Tool => "tool",
            Speaker::Injected => "injected",
            Speaker::Unknown => "unknown",
        }
    }

    pub fn from_word(word: &str) -> Option<Speaker> {
        [
            Speaker::Person,
            Speaker::Agent,
            Speaker::Counterparty,
            Speaker::System,
            Speaker::Tool,
            Speaker::Injected,
            Speaker::Unknown,
        ]
        .into_iter()
        .find(|s| s.word() == word)
    }
}
