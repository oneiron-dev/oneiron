//! The tag slot: the forms of the call of `model.tag` and of the tagger's request and answer.
// NAMES[model-routing]: this crate cannot name that pack's crate, so its forms are spelt here a second time, from
// its published names (`CallAsked`, `CallAnswered`; postcard, fields and variants in this order). The request and
// the answer of the tag slot travel as JSON text in one text part; their form is the old tagger wire's
// (`crates/oneiron-verb-wire/src/memory/extraction/types.rs` and the records crate's `EncoderInput`).

use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAsked {
    pub bind: Bind,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub params: BTreeMap<String, String>,
    pub schema: Option<String>,
    pub deadline: Option<Moment>,
    pub nobody_waits: bool,
    /// A Speak call's voice; a tag call names none.
    pub voice: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bind {
    Role(String),
    Purpose(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Part {
    Text { text: String, signature: Option<String> },
    Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    ToolCall { call_id: String, name: String, input: String, signature: Option<String> },
    ToolResult { call_id: String, output: String, is_error: bool },
    Image { media_type: String, image: ImageContent },
    Audio { media_type: String, data: String },
    Vector { values: Vec<f32> },
    Score { index: u32, score: f32 },
    ImageMask { media_type: String, image: ImageContent },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasoningKind {
    Full,
    Summary,
    Encrypted,
    Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageContent {
    Base64 { data: String },
    Url { url: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: String,
}

/// The head of `CallAnswered`: the fields after `served.model` (the locality, what was passed over, the cost, the
/// attempt) are not read here, and postcard lets a reader stop early.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnsweredHead {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub served_offer: String,
    pub served_model: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Finish {
    Stop,
    Length,
    ToolCalls,
    ContentFiltered,
    Cancelled,
    Other { name: String },
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: [u64; 3],
    pub output: [u64; 3],
}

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

/// `model.offers`: which offers would serve this caller here, in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersAsked {
    pub bind: Bind,
    pub kind: CallKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallKind {
    Generate,
    Embed,
    Rerank,
    Tag,
    Score,
    Transcribe,
    Speak,
    Image,
}

/// The head of `OffersShown`: the offers that cannot serve are not read here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShownHead {
    pub role: String,
    pub able: Vec<OfferAble>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAble {
    pub offer: String,
    pub model: String,
    pub provider: String,
    pub locality: Locality,
    pub paid: PaidBy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locality {
    OnDevice,
    OwnServer,
    ThirdParty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaidBy {
    Use,
    Plan,
    Free,
}
