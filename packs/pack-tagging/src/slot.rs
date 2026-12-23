//! The tag slot: the forms of the call of `model.tag`, from the crate of the forms the pack `model-routing` publishes,
//! and the forms of the tagger's request and answer, which are this pack's.
// The request and the answer of the tag slot travel as JSON text in one text part; their form is the old tagger
// wire's (`crates/oneiron-verb-wire/src/memory/extraction/types.rs` and the records crate's `EncoderInput`).

use serde::{Deserialize, Serialize};

pub use forms_model_call::{
    Bind, CallAnswered, CallAsked, CallKind, Finish, ImageContent, Locality, Message, OfferAble,
    OffersAsked, OffersShown, PaidBy, Part, ReasoningKind, Role, ToolSpec,
};

/// The words of `model.tag` that mean "no tagger serves the tag slot here": the role is bound to nothing, or
/// nothing bound can be tried on this machine.
pub const NO_TAGGER_WORDS: &[&str] = &["model.no_offer", "pack.route_halted", "gate.no_such_verb"];

/// The tagger's request for one turn (the old `EncoderInput`), as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagRequest {
    pub turn: String,
    pub messages: Vec<TagMessage>,
    /// Earlier turns, oldest first. Spans index `messages` only.
    pub context: Vec<TagTurn>,
    /// Later turns, oldest first: only a second reading carries them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub following: Vec<TagTurn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagMessage {
    pub id: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TagTurn {
    pub turn: String,
    pub messages: Vec<TagMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

/// The tagger's answer for one input (the old `EncoderOutput`), read strictly: a field outside the form refuses it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct TagAnswer {
    pub spans: Vec<Span>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vad: Option<WireVad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context_links: Vec<WireContextLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speaker_links: Vec<WireSpeakerLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mood_parts: Vec<WireMoodPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relations: Option<Vec<WireRelation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_sha16: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub message: usize,
    pub start: usize,
    pub end: usize,
    pub label: String,
    pub confidence: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub span: usize,
    pub antecedent: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WireVad {
    pub valence: f32,
    pub arousal: f32,
    pub dominance: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WireContextLink {
    pub span: usize,
    pub turn: String,
    pub message: String,
    pub start: usize,
    pub end: usize,
    pub confidence: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WireSpeakerLink {
    pub span: usize,
    /// `speaker` or `addressee`.
    pub target: WireTarget,
    pub confidence: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WireTarget {
    Speaker,
    Addressee,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WireMoodPart {
    pub message: usize,
    pub start: usize,
    pub end_message: usize,
    pub end: usize,
    pub vad: WireVad,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WireRelation {
    pub head: usize,
    pub tail: usize,
    pub label: String,
    pub confidence: f32,
}
