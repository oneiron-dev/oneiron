//! The forms of `model-routing` this pack calls (`model.score`, `model.generate`, `model.offers`), spelt again as its
//! published names give them (its names with the forms at its commit 8fe32ced: `Unable` holds eleven variants and ends
//! in `PaidNotCarried`, `AnswerKept`, `OutsideAgent`; `CallAnswered` ends in `partial`, `ServedBy` in
//! `model_answered`): a pack's crate cannot name another pack's crate. Postcard, fields and variants in the published
//! order. Only the forms the calls need. Not copied, because this pack neither sends nor reads them: `Offer` (a row
//! of the catalogue: `outside_agent` reaches a caller only as `Unable::OutsideAgent`), `AttemptAsked` (with
//! `rung_of_walk` at its end) and `Bound` (the answer of `model.bind`): the walk inside a call sends them, never this
//! pack. Every refusal of a call is a rung's error to this pack, whatever its word (`model.failure.timeout` at a
//! first run past the deadline, `model.not_confirmed` on a run again, `model.offer_outside_agent`): no word is matched.
//! `tests::the_forms_of_model_routing_read_byte_for_byte_as_its_own_crate_writes_them` compares the requests and
//! answers of each verb with that pack's own crate, a dev-dependency; the test `real_hub` calls the real hub.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The verbs and their form names.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SCORE: Name = Name::new("model.score");
    pub const GENERATE: Name = Name::new("model.generate");
    pub const OFFERS: Name = Name::new("model.offers");
    /// The hub's own verbs its walk calls inside a call of this pack (its names, part 2): the pack's Grant names them.
    pub const BIND: Name = Name::new("model.bind");
    pub const ATTEMPT_FREE: Name = Name::new("model.attempt.free");
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bind {
    Role(String),
    Purpose(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    /// In an Image call: the mask of the reference image before it.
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAsked {
    pub bind: Bind,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub params: BTreeMap<String, String>,
    pub schema: Option<String>,
    pub deadline: Option<Moment>,
    pub nobody_waits: bool,
    /// A Speak call's voice, by the provider's own name; none for every call of this pack.
    pub voice: Option<String>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputUsage {
    pub total: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputUsage {
    pub total: u64,
    pub text: u64,
    pub reasoning: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: InputUsage,
    pub output: OutputUsage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locality {
    OnDevice,
    OwnServer,
    ThirdParty,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CooldownWhy {
    RateWindow,
    SpentWindow,
    SpentCredit,
    Unhealthy,
    Cleared,
    Recovered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unable {
    NotInCatalogue,
    KindNotServed,
    Cooling { until: Moment, why: CooldownWhy },
    NotReadyHere,
    OutsideCallersModels,
    Retired,
    Unpaid,
    Failed(FailureClass),
    /// Paid by use: not served until the core carries a paid request inside its act.
    PaidNotCarried,
    /// The call is off the record and the offer's filler has not said that it keeps no answer.
    AnswerKept,
    /// The offer's row is marked `outside_agent`: no walk hands it a call.
    OutsideAgent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedOver {
    pub offer: String,
    pub why: Unable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedBy {
    pub offer: String,
    pub model: String,
    pub locality: Locality,
    pub passed_over: Vec<PassedOver>,
    pub cost: Option<u64>,
    pub attempt: Id,
    pub model_answered: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnswered {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub served: ServedBy,
    /// A part of the request failed with this failure and the rest answered.
    pub partial: Option<Failure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersAsked {
    pub bind: Bind,
    pub kind: CallKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaidBy {
    Use,
    Plan,
    Free,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAble {
    pub offer: String,
    pub model: String,
    pub provider: String,
    pub locality: Locality,
    pub paid: PaidBy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShown {
    pub role: String,
    pub able: Vec<OfferAble>,
    pub unable: Vec<PassedOver>,
}

/// The able offers of an answer of `model.offers`, read WITHOUT its list of offers passed over: postcard cannot step
/// over a value it cannot read, so one passed-over offer with a reason this copy does not know (added after it)
/// would otherwise make the whole answer unreadable and hide every able offer. `None`: the answer does not read.
pub fn able_offers(bytes: &[u8]) -> Option<Vec<OfferAble>> {
    // The fields of `OffersShown` before `unable`, in its order: `role`, `able`.
    postcard::take_from_bytes::<(String, Vec<OfferAble>)>(bytes).ok().map(|((_, able), _)| able)
}
