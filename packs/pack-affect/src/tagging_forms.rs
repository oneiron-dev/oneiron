//! The forms of `tag.read`, spelt again EXACTLY from the published names file of the pack `tag` (as of its commit
//! f607acda): a pack's crate cannot name another pack's crate.
//! NAMES[tagging]: postcard, fields in the order written there. Only `tag.read` is called, with its place in the
//! frame; no other form of an observation is defined here, and nothing of it is stored by this pack: only its mood
//! and its moment are read.

use crate::forms::Vad;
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
    /// The label map in force: label -> the kind of thing it names.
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub envelope: Envelope,
    pub mentions: Vec<Mention>,
    pub relations: Option<Vec<Relation>>,
    pub mood: Mood,
    pub context_links: Vec<ContextLink>,
    pub speaker_links: Vec<SpeakerLink>,
    pub observed_at: Moment,
    /// The messages of the turn the tagger read, in order.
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

/// `whole`: the mood of the whole turn; `carried`: `whole` is the EARLIER observation's (read it as stale);
/// `parts`: the windows' own moods.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    pub whole: Option<Vad>,
    pub carried: bool,
    pub parts: Vec<MoodPart>,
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
    /// The turn's one reading and whether it is stale: the whole turn's (stale when carried from the earlier
    /// observation), else the mean of its windows; `None` when the tagger read no mood, and when a window's mood is
    /// off the page's scale (the mean clamps: an infinite part would read as a reading in range).
    pub fn reading(&self) -> Option<(Vad, bool)> {
        match self.whole {
            Some(vad) => Some((vad, self.carried)),
            None if self.parts.iter().any(|p| crate::sums::out_of_range(&p.vad).is_some()) => None,
            None => crate::sums::mean(&self.parts.iter().map(|p| p.vad).collect::<Vec<_>>()).map(|vad| (vad, false)),
        }
    }
}
