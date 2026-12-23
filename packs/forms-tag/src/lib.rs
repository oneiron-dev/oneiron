//! The forms of `tag.read`: the tags one turn was given, whom it speaks to and of, and how fresh they are. Every other
//! crate that sends or reads one names this crate: `pack-tagging` is the publisher, and no other crate spells a type
//! of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a tagger observed in one turn: the one current observation of that turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub envelope: Envelope,
    /// The spans the tagger marked, in the order it gave them.
    pub mentions: Vec<Mention>,
    /// The candidate relations between two mentions. `None`: the tagger has no relation head. `Some(empty)`:
    /// it read the turn and found none.
    pub relations: Option<Vec<Relation>>,
    pub mood: Mood,
    /// Mentions whose antecedent is in an earlier turn the tagger was shown.
    pub context_links: Vec<ContextLink>,
    /// Mentions that are the speaker or the addressee of the turn.
    pub speaker_links: Vec<SpeakerLink>,
    /// When it was saved (the recording clock of the act that saved it).
    pub observed_at: Moment,
    /// The messages of the turn the tagger read, in order: `Mention::message` and a mood part's two message
    /// numbers are indexes into THIS list (a turn's message with no text is not in it).
    pub messages: Vec<RowKey>,
}

/// The identity of what made an observation. Two observations with the same envelope are interchangeable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    /// The fingerprint of everything the tagger was shown: the turn, the earlier talk and, at a second reading,
    /// the later turns. `tag.read` answers [`Freshness::Stale`] when it no longer matches.
    pub input_hash: Id,
    /// The fingerprint of the turn's own messages alone, for a reading that was shown later turns (they move
    /// with the conversation): whether the offsets still index the turn's words. `None` for a first reading.
    pub text_hash: Option<Id>,
    pub reading: Reading,
    pub made_by: MadeBy,
    /// The model that answered, as `model.tag` names it. For held tags: the name the import gave, which is the
    /// CALLER'S WORD, data and no proof; who landed them is the writer of the observation's record, the actor
    /// the Gate judged for that call.
    pub model: String,
    /// The served stack (checkpoint and heads) the answer named beside the model, when it named one.
    pub stack: Option<String>,
    /// The fingerprint of the decode parameters in force when it was saved: the label map and the window.
    pub labels_hash: Id,
}

/// Which reading of a turn an observation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reading {
    /// The turn and the earlier talk, never a later turn.
    First,
    /// Read again after `tag.again_after` later turns, which the tagger was shown too.
    Second,
}

/// Where an observation's tags came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeBy {
    /// The tag slot's model, through `model.tag`.
    Tagger,
    /// Tags that came with an import, landed with no model call.
    Held,
}

/// One span the tagger marked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mention {
    pub message: u32,
    pub start: u32,
    pub end: u32,
    /// The tagger's label, as it gave it (a role label such as a possessive role is kept as given).
    pub label: String,
    pub confidence: f32,
    /// The nearest earlier mention of this turn the tagger says is the same thing.
    pub antecedent: Option<Antecedent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Antecedent {
    pub mention: u32,
    /// The tagger's confidence in the link, when it gave one.
    pub confidence: Option<f32>,
}

/// A candidate relation the tagger read between two mentions. It is no claim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    pub head: u32,
    pub tail: u32,
    pub label: String,
    pub confidence: f32,
}

/// The mood the tagger measured. A turn read in several windows has no measured mood of the whole of it: the
/// mood the turn's earlier observation held stays in `whole`, marked `carried`, beside the windows' own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    pub whole: Option<Vad>,
    /// True when `whole` is an earlier observation's, not this answer's: read it as stale.
    pub carried: bool,
    pub parts: Vec<MoodPart>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vad {
    pub valence: f32,
    pub arousal: f32,
    pub dominance: f32,
}

/// The mood of one window: from `message`/`start` to `end_message`/`end`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoodPart {
    pub message: u32,
    pub start: u32,
    pub end_message: u32,
    pub end: u32,
    pub vad: Vad,
}

/// A mention whose antecedent is a stretch of an earlier turn the tagger was shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextLink {
    pub mention: u32,
    pub turn: RowKey,
    pub message: u32,
    pub start: u32,
    pub end: u32,
    pub confidence: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeakerTarget {
    Speaker,
    Addressee,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeakerLink {
    pub mention: u32,
    pub target: SpeakerTarget,
    pub confidence: f32,
}

/// `tag.read`: the turns asked for, by the keys of their rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub turns: Vec<RowKey>,
}

/// What `tag.read` answers: one entry for each asked turn that has an observation the caller is shown, in the
/// order asked. A turn with none, and one the caller may not read, are left out alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub turns: Vec<TurnObserved>,
    /// The label map in force (`tag.labels`): a label of a mention to the kind of thing it names. It maps NAME
    /// labels only: a label that is not in it names no entity (a pronoun's label stays out, so a pronoun is never
    /// linked by its own text).
    pub labels: BTreeMap<String, String>,
    /// The relation map in force (`tag.relations`): a relation's label to the predicate it suggests. A label that
    /// is not in it suggests none. It is read at use: a new map needs no new reading of a turn.
    pub relations: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnObserved {
    pub turn: RowKey,
    pub state: Freshness,
    pub observation: Observation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Freshness {
    /// Made from the input as it reads now.
    Current,
    /// The turn, or talk the tagger was shown with it, changed since: do not use it as current.
    Stale,
}
