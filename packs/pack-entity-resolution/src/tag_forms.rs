//! The forms of `tag.read`, spelt again exactly as the pack `tag` publishes them (its names file as of its commit
//! f607acda, whose forms of the hearers are byte for byte those of d60e3ae4): a pack's crate cannot name another
//! pack's crate. This is no second form of an observation: it is the published one, field by field, in the published
//! order. Only `tag.read` is called. The observation is a derived Record of Memory's, which a hearer is told of.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub envelope: Envelope,
    pub mentions: Vec<Mention>,
    pub relations: Option<Vec<Relation>>,
    pub mood: Mood,
    pub context_links: Vec<ContextLink>,
    pub speaker_links: Vec<SpeakerLink>,
    pub observed_at: Moment,
    /// The messages of the turn the tagger read, in order: `Mention.message` indexes this list.
    pub messages: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub input_hash: Id,
    pub text_hash: Option<Id>,
    pub reading: Reading,
    pub made_by: MadeBy,
    pub model: String,
    pub stack: Option<String>,
    pub labels_hash: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reading {
    First,
    Second,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeBy {
    Tagger,
    Held,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mention {
    pub message: u32,
    pub start: u32,
    pub end: u32,
    pub label: String,
    pub confidence: f32,
    pub antecedent: Option<Antecedent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Antecedent {
    pub mention: u32,
    pub confidence: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    pub head: u32,
    pub tail: u32,
    pub label: String,
    pub confidence: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    pub whole: Option<Vad>,
    pub carried: bool,
    pub parts: Vec<MoodPart>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vad {
    pub valence: f32,
    pub arousal: f32,
    pub dominance: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoodPart {
    pub message: u32,
    pub start: u32,
    pub end_message: u32,
    pub end: u32,
    pub vad: Vad,
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub turns: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub turns: Vec<TurnObserved>,
    /// The label map in force: a label that names an entity -> the kind of thing it names. A label not in it names
    /// no entity (a pronoun's label stays out).
    pub labels: BTreeMap<String, String>,
    /// The relation map in force: relation label -> predicate.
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
    Current,
    Stale,
}
