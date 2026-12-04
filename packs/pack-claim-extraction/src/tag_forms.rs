//! The forms of `tagging`'s read `tag.read`, spelled again exactly from its names page (`shared/names/tagging.md`,
//! as of its fourth mend run): postcard, fields in the order written, variants numbered from 0. A pack's crate
//! cannot name another pack's crate; a test compares these bytes with the landed pack's.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub turns: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub turns: Vec<TurnObserved>,
    /// The label map in force: a label -> the kind of thing a mention with it names (name labels only).
    pub labels: BTreeMap<String, String>,
    /// The relation map in force: a relation's label -> the predicate it suggests.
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

/// `start..end`: UTF-8 byte offsets into the message `message` indexes, half open, on character boundaries.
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
