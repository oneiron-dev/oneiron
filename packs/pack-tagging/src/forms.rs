//! The forms of the tag pack: the stored form of an observation, and the arguments and outputs of its verbs
//! (postcard, fields in the order written here, enum variants numbered from 0 in the order written here).
//!
//! THE FORM OF AN OBSERVATION is defined here and nowhere else: a pack that hears `tag.observation` reads it
//! through `tag.read` and spells these types again, exactly. A turn is named by the key of its row (`RowKey`).
//! Offsets are UTF-8 byte offsets, half open, into the text of ONE message of the turn; `message` counts the
//! turn's messages from 0, `mention` counts the observation's mentions from 0.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The key of the observation numbered `made` (from 0) of a turn of the KEEPER'S (`memory.turn`): made from the turn
/// and the number alone, so a pack that may read the observation and cannot call `tag.read` finds it by its key.
/// No number is used twice: a key whose row was archived or erased takes no row again.
pub fn observation_key(turn: &RowKey, made: u64) -> RowKey {
    use core_pack_api::rows::memory::{RecordId, record_key};
    record_key(RecordId::of(&[crate::kinds::OBSERVATION.as_str().as_bytes(), &observation_origin(turn, made)]))
}

pub(crate) fn observation_origin(turn: &RowKey, made: u64) -> [u8; 33] {
    Id::of(Purpose::new("tag.observation"), &[&turn.key, &made.to_be_bytes()]).to_stored()
}

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const READ_ARGS: Name = Name::new("tag.form.read_args");
    pub const READ_OUTPUT: Name = Name::new("tag.form.read_output");
    pub const STATUS_ARGS: Name = Name::new("tag.form.status_args");
    pub const STATUS_OUTPUT: Name = Name::new("tag.form.status_output");
    pub const TURN_ARGS: Name = Name::new("tag.form.turn_args");
    pub const TURN_OUTPUT: Name = Name::new("tag.form.turn_output");
    pub const FORGET_ARGS: Name = Name::new("tag.form.forget_args");
    pub const FORGET_OUTPUT: Name = Name::new("tag.form.forget_output");
    /// The entry that hears is handed the core's stretch of changes; a firing of `tag.pay` the key of its row.
    pub const HEARD: Name = Name::new("tag.form.heard");
    pub const ARMED_ABOUT: Name = Name::new("tag.form.armed_about");
    pub const NOTHING: Name = Name::new("tag.form.nothing");
    pub const MARKED: Name = Name::new("tag.form.marked");
}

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeakerLink {
    pub mention: u32,
    pub target: SpeakerTarget,
    pub confidence: f32,
}

/// `tag.read`: the turns asked for, by the keys of their rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ReadArgs {
    pub turns: Vec<RowKey>,
}

/// What `tag.read` answers: one entry for each asked turn that has an observation the caller is shown, in the
/// order asked. A turn with none, and one the caller may not read, are left out alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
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

/// `tag.status`: the turns asked about; empty asks for every armed turn the caller is shown at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatusArgs {
    pub turns: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatusOutput {
    pub armed: Vec<TurnArmed>,
}

/// One turn that waits for a reading on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnArmed {
    pub turn: RowKey,
    pub reading: Reading,
    pub armed_at: Moment,
}

/// `tag.turn`: tag this turn now. With `held`, the tags that came with an import land through the same checks
/// and no model is called.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnArgs {
    pub turn: RowKey,
    pub held: Option<HeldTags>,
}

/// Tags an import carried for one turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldTags {
    /// What made them, as the import names it.
    pub model: String,
    /// The tagger's answer, as JSON text in the form of the tag slot's answer.
    pub answer: String,
    /// The messages the tags were read from, in the order their spans index, when that is not the turn's own
    /// order of messages with text. The tags land only when they read all of the turn's text: every message the
    /// turn shows was sent, and every span names a sent message the turn shows with the text it was sent with.
    pub sent: Option<Vec<SentMessage>>,
}

/// One message as an import's tagger read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentMessage {
    pub message: RowKey,
    pub text: String,
}

/// What `tag.turn`, `tag.pay` answer: ids, a state and a count, never a word of the turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnOutput {
    pub turn: RowKey,
    pub outcome: Outcome,
    pub mentions: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// A new observation replaced the old one whole, or was the first.
    Saved,
    /// The turn already holds an observation under the same envelope: nothing was written.
    Unchanged,
    /// Nothing is owed: the turn is gone or has no text; or, for a firing, a verb ended what it was owed, `tag.on`
    /// is off, or the Owner said no to its call of the tag slot (the turn is then passed over).
    OwesNothing,
    /// A firing whose answer was refused for good: nothing was saved, and the reading stays owed until
    /// `tag.remark` arms it again; its receipt ends in `tag.reading_refused`.
    Refused,
}

/// `tag.forget`: drop this turn's observation and disarm it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetArgs {
    pub turn: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetOutput {
    pub turn: RowKey,
    pub dropped: bool,
}

/// What `tag.mark` and `tag.remark` answer: how many turns were armed, how many rows dropped, and how many turns
/// that lack a current observation were left as they are because they already wait for a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Marked {
    pub armed: u32,
    pub dropped: u32,
    pub waiting: u32,
}

/// The shipped label map (`tag.labels`): which kind of thing a label of the tagger names.
pub fn shipped_labels() -> core_pack_api::decls::setting::Value {
    text_map(&[])
}

/// The shipped relation map (`tag.relations`): which predicate a relation label suggests.
pub fn shipped_relations() -> core_pack_api::decls::setting::Value {
    text_map(&[])
}

fn text_map(entries: &[(&str, &str)]) -> core_pack_api::decls::setting::Value {
    use core_pack_api::decls::setting::Value;
    Value::Map(entries.iter().map(|(label, names)| (label.to_string(), Value::Text(names.to_string()))).collect())
}
