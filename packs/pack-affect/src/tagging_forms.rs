//! The forms of `tag.read`, spelt again EXACTLY from the published names file of the pack `tag`
//! (`shared/names/tagging.md`, names commit 68efccbf): a pack's crate cannot name another pack's crate.
//! NAMES[tagging]: postcard, fields in the order written there. Only `tag.read` is called; no other form of
//! an observation is defined here, and nothing of it is stored by this pack: only its mood is read.

use crate::forms::Vad;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub turns: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadOutput {
    pub turns: Vec<TurnObserved>,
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub input_hash: Id,
    pub text_hash: Id,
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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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
pub enum Mood {
    None,
    Whole(Vad),
    Parts(Vec<MoodPart>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeakerLink {
    pub mention: u32,
    pub target: SpeakerTarget,
    pub confidence: f32,
}

impl Mood {
    /// The turn's one reading: the whole turn's, or the mean of its parts; `None` when the tagger read no mood.
    pub fn reading(&self) -> Option<Vad> {
        match self {
            Mood::None => None,
            Mood::Whole(vad) => Some(*vad),
            Mood::Parts(parts) => crate::sums::mean(&parts.iter().map(|p| p.vad).collect::<Vec<_>>()),
        }
    }
}
