//! The hub's forms this pack reads and writes, spelled again from `shared/names/model-routing.md` part 1 (a pack
//! names no other pack). Postcard: fields in the order written, variants numbered from 0. A test compares one
//! request and one answer byte for byte with the hub's own crate (`tests/personal_asr/slot.rs`).
// NAMES[model-routing]

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The hub's form names for the port `model.slot`.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SLOT_REQUEST: Name = Name::new("model.form.slot_request");
    pub const SLOT_ANSWER: Name = Name::new("model.form.slot_answer");
    pub const NOTHING: Name = Name::new("model.form.nothing");
    pub const SLOT_DESCRIBED: Name = Name::new("model.form.slot_described");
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginHandle {
    pub login: Id,
    pub account: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub provider: String,
    pub codec: String,
    pub host: Option<String>,
    pub base_path: String,
    pub login: Option<LoginHandle>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelLimits {
    pub streaming: bool,
    pub tool_calling: bool,
    pub tool_results: bool,
    pub image_input: bool,
    pub audio_input: bool,
    pub json_response: bool,
    pub reasoning: bool,
    pub context_tokens: u64,
    pub max_output_tokens: u64,
    pub prefill: bool,
    pub reasoning_history: bool,
    pub provider_max_output_tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotRequest {
    pub kind: CallKind,
    pub model: String,
    pub route: Route,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub params: BTreeMap<String, String>,
    pub provider_options: BTreeMap<String, String>,
    pub schema: Option<String>,
    pub deadline: Option<Moment>,
    pub limits: ModelLimits,
    pub voice: Option<String>,
    pub raw_controls: Vec<String>,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputUsage {
    pub total: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputUsage {
    pub total: u64,
    pub text: u64,
    pub reasoning: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: InputUsage,
    pub output: OutputUsage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub finish: Finish,
    pub usage: Option<Usage>,
    /// The name the answer names: for this pack, the base and the adapter's version (`<base>+asr.v<version>`).
    pub model_answered: Option<String>,
    pub partial: Option<Failure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureClass {
    RateLimited,
    QuotaSpent,
    ServerError,
    Timeout,
    NotSent,
    RouteRefused,
    Auth,
    SeatSignedOut,
    Empty,
    InvalidRequest,
    ContextExceeded,
    ContentFiltered,
    Unsupported,
    CutAfterSend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpentKind {
    Window,
    Credit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub class: FailureClass,
    pub retry_after_secs: Option<u64>,
    pub resets_at: Vec<u64>,
    pub spent: Option<SpentKind>,
    /// At most 200 bytes; never a part of the request or the answer.
    pub detail: String,
}

impl Failure {
    pub fn of(class: FailureClass, detail: &str) -> Failure {
        Failure { class, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: detail.to_string() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SlotAnswer {
    Served { parts: Vec<Part>, terminal: Terminal },
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelHere {
    pub model: String,
    pub ready: bool,
    pub kinds: Vec<CallKind>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotDescribed {
    pub models: Vec<ModelHere>,
    pub serve_keeps_no_answer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bind {
    Role(String),
    Purpose(String),
}

/// The input of `model.transcribe` (the teacher's call).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAsked {
    pub bind: Bind,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub params: BTreeMap<String, String>,
    pub schema: Option<String>,
    pub deadline: Option<Moment>,
    pub nobody_waits: bool,
    pub voice: Option<String>,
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

/// The input of `model.offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersAsked {
    pub bind: Bind,
    pub kind: CallKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAble {
    pub offer: String,
    pub model: String,
    pub provider: String,
    pub locality: Locality,
    pub paid: PaidBy,
}

/// The head of the hub's `OffersShown`: the role and the offers able to serve it, in the order a walk tries them.
/// Read with `postcard::take_from_bytes`; the offers passed over after them are not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShownHead {
    pub role: String,
    pub able: Vec<OfferAble>,
}

/// The input of `model.attempt.free`: one attempt at the offer it names, and no other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttemptAsked {
    pub offer: String,
    pub kind: CallKind,
    pub call: CallAsked,
    pub ends_when_held: bool,
}

/// The head of the answer of `model.attempt.free`: the filler's answer, then the model and where it was served.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttemptAnsweredHead {
    pub answer: SlotAnswer,
    pub model: String,
    pub locality: Locality,
}

/// The head of the hub's `CallAnswered`: the parts, the finish, the usage, then the first three fields of
/// `ServedBy`. Read with `postcard::take_from_bytes`, the rest (the offers passed over) is not read: the teacher
/// needs the text and where it was served.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnsweredHead {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub offer: String,
    pub model: String,
    pub locality: Locality,
}
