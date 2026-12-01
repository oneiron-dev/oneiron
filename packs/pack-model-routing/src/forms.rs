//! Every form the pack's verbs and its port carry. Encoded with postcard, fields in the order written here; a field
//! that is JSON (a tool's input, a schema, a parameter) travels as JSON TEXT in a `String`, because postcard carries
//! no free-form value. The core never reads these.
//!
//! The port's forms stand first: a filler of `model.slot` and every calling pack build against them alone. They are
//! the old wire-neutral protocol (old `crates/oneiron-model/src/llm/protocol.rs`, `error.rs`, `backend.rs`): the
//! ordered parts, the stream events and the failure classes are kept; the backend trait became the port's two
//! operations.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    /// `()`.
    pub const NOTHING: Name = Name::new("model.form.nothing");
    /// [`super::SlotRequest`].
    pub const SLOT_REQUEST: Name = Name::new("model.form.slot_request");
    /// [`super::SlotAnswer`].
    pub const SLOT_ANSWER: Name = Name::new("model.form.slot_answer");
    /// [`super::SlotDescribed`].
    pub const SLOT_DESCRIBED: Name = Name::new("model.form.slot_described");
    /// [`super::CallAsked`].
    pub const CALL_ASKED: Name = Name::new("model.form.call_asked");
    /// [`super::CallAnswered`].
    pub const CALL_ANSWERED: Name = Name::new("model.form.call_answered");
    /// [`super::AttemptAsked`].
    pub const ATTEMPT_ASKED: Name = Name::new("model.form.attempt_asked");
    /// [`super::AttemptAnswered`].
    pub const ATTEMPT_ANSWERED: Name = Name::new("model.form.attempt_answered");
    /// [`super::OffersAsked`].
    pub const OFFERS_ASKED: Name = Name::new("model.form.offers_asked");
    /// [`super::OffersShown`].
    pub const OFFERS_SHOWN: Name = Name::new("model.form.offers_shown");
    /// [`super::ChooseAsked`].
    pub const CHOOSE_ASKED: Name = Name::new("model.form.choose_asked");
    /// [`super::Chosen`].
    pub const CHOSEN: Name = Name::new("model.form.chosen");
    /// [`super::Provider`].
    pub const PROVIDER: Name = Name::new("model.form.provider");
    /// [`super::Model`].
    pub const MODEL: Name = Name::new("model.form.model");
    /// [`super::Offer`].
    pub const OFFER: Name = Name::new("model.form.offer");
    /// [`super::Season`].
    pub const SEASON: Name = Name::new("model.form.season");
    /// [`super::Named`].
    pub const NAMED: Name = Name::new("model.form.named");
    /// [`super::RowsChanged`].
    pub const ROWS_CHANGED: Name = Name::new("model.form.rows_changed");
}

/// The ceilings on what a caller, a filler or a catalogue row can choose. No Setting lifts them.
pub mod bounds {
    /// The longest name of a role, a purpose, an offer, a provider, a model or a season, in bytes.
    pub const NAME_BYTES: usize = 200;
    /// The most offers one role is bound to, and the most roles of one season.
    pub const LIST_ENTRIES: usize = 64;
    /// The most messages of one request, and the most parts of one message or of one answer. Set high: a long
    /// run's transcript is thousands of messages.
    pub const PARTS: usize = 65_536;
    /// The most reset times one failure names (the old ladder read at most this many windows).
    pub const RESETS: usize = 8;
}

// ---------------------------------------------------------------------------------------------------------------
// The port `model.slot`
// ---------------------------------------------------------------------------------------------------------------

/// The kind of call a request asks a filler for. One port carries all eight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CallKind {
    /// Messages in; text, reasoning and tool calls out.
    Generate,
    /// Text parts in; one [`Part::Vector`] out for each, in order.
    Embed,
    /// The first message is the query, each further message one document; one [`Part::Score`] out for each document.
    Rerank,
    /// One text part that holds the tag slot's request as JSON text; one text part out, its answer as JSON text.
    Tag,
    /// As `Rerank`, with scores that are not an order: the first message is the question, each further one a candidate.
    Score,
    /// Audio parts in; text out.
    Transcribe,
    /// Text in; audio out.
    Speak,
    /// Text and reference images in; images out.
    // CHOICE[video]: the old video jobs have no kind of call among the eight of the design; none is added here.
    Image,
}

/// Who speaks in a message (old `LlmMessageRole`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

/// What a reasoning part holds (old `ReasoningPartKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReasoningKind {
    #[default]
    Full,
    Summary,
    /// Only the provider can read it; it is carried back unchanged.
    Encrypted,
    /// Only its length is known.
    Count,
}

/// An image, by its bytes or by where it is (old `ImageContent`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageContent {
    /// Standard base64 of the bytes.
    Base64 { data: String },
    Url { url: String },
}

/// One part of a message: the same shape in a request and in an answer, in order (old `ContentPart`). The last two
/// are the answers of the kinds of call that give numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Part {
    Text { text: String, signature: Option<String> },
    Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    /// `input` is JSON text.
    ToolCall { call_id: String, name: String, input: String, signature: Option<String> },
    /// `output` is JSON text.
    ToolResult { call_id: String, output: String, is_error: bool },
    Image { media_type: String, image: ImageContent },
    /// `data` is standard base64 of the bytes.
    Audio { media_type: String, data: String },
    /// One embedding.
    Vector { values: Vec<f32> },
    /// The score of the document or candidate at `index` (counted from 0 among the messages after the first).
    Score { index: u32, score: f32 },
}

/// One message: who speaks and its ordered parts (old `LlmMessage`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}

/// A tool the model may call (old `LlmToolSpec`). `input_schema` is JSON text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: String,
}

/// The kept login a filler names in its request frame: ids only, never a value. The broker places the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginHandle {
    pub login: Id,
    pub account: Id,
}

/// Where and how the filler speaks to the model: copied from the `model.provider` row of the offer, because a
/// filler is shown no row of this pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// The provider's name in the catalogue (`anthropic`, `openrouter`, `this-machine`).
    pub provider: String,
    /// The codec of this kind of call at this provider, as the filler names its protocols
    /// (`anthropic.messages`, `openai.responses`, `openai.chat`, `gemini.generate`, `local`).
    pub codec: String,
    /// The host of the endpoint; none for a model on this machine.
    pub host: Option<String>,
    /// The path under the host that the codec's own paths start from (`/v1`).
    pub base_path: String,
    /// The kept login, when the provider needs one.
    pub login: Option<LoginHandle>,
}

/// The request of `model.slot.serve`: one call to one model, in no provider's dialect (old `LlmRequest`; the old
/// envelope, lease and segment manifest are the Gate's).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotRequest {
    pub kind: CallKind,
    /// The provider's own name for the model, as the offer row gives it.
    pub model: String,
    pub route: Route,
    /// The request as ordered parts.
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    /// Wire-neutral parameters (`temperature`, `max_output_tokens`, `reasoning_effort`), each value JSON text. A
    /// parameter that names a model, a route or a provider is refused by the walk before the filler is called.
    pub params: BTreeMap<String, String>,
    /// Options of one provider, by its name, each value JSON text.
    pub provider_options: BTreeMap<String, String>,
    /// The JSON schema the reply must fit, as JSON text.
    pub schema: Option<String>,
    /// The one deadline of the call: the filler waits no longer than this. None: the caller set none.
    pub deadline: Option<Moment>,
}

/// The parameter that names, as a JSON array of names, the parameters only a model on the owner's own server or on
/// this device is sent (an answer cap, sampling). It never reaches a filler itself.
pub const OWN_SERVER_ONLY_PARAM: &str = "own_server_only";

/// The parameters a filler is sent for an offer of this locality (old `LlmRequest::wire_params`): the call's
/// parameters less [`OWN_SERVER_ONLY_PARAM`], and, for a third party's offer, less those it names. `None` when that
/// parameter is not a JSON array of names: the request itself is wrong.
pub fn wire_params(params: &BTreeMap<String, String>, locality: Locality) -> Option<BTreeMap<String, String>> {
    let own_server_only: Vec<String> = match params.get(OWN_SERVER_ONLY_PARAM) {
        None => Vec::new(),
        Some(names) => serde_json::from_str(names).ok()?,
    };
    let hosted = locality == Locality::ThirdParty;
    Some(params.iter().filter(|(name, _)| name.as_str() != OWN_SERVER_ONLY_PARAM && !(hosted && own_server_only.contains(name))).map(|(name, value)| (name.clone(), value.clone())).collect())
}

/// Why the model stopped (old `FinishReason`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Finish {
    Stop,
    Length,
    ToolCalls,
    ContentFiltered,
    Cancelled,
    /// A reason of the provider's own, by its name.
    Other { name: String },
    /// The stream ended with two terminals that disagree.
    Incomplete,
}

impl Finish {
    /// A provider's own reason, by its name (old `provider_finish_reason`): a name that begins with `fallback:` or
    /// `authored:` is the engine's own to write, so a provider's is marked as the provider's.
    pub fn of_provider(name: &str) -> Finish {
        let reserved = name.starts_with("fallback:") || name.starts_with("authored:");
        Finish::Other { name: if reserved { format!("provider:{name}") } else { name.to_string() } }
    }
}

/// The tokens a call read (old `LlmInputUsage`). The cached tokens are lines of their own: they have their own price.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InputUsage {
    pub total: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// The tokens a call wrote (old `LlmOutputUsage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OutputUsage {
    pub total: u64,
    pub text: u64,
    pub reasoning: u64,
}

/// The usage a provider reported (old `LlmUsage`, without the provider's raw answer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Usage {
    pub input: InputUsage,
    pub output: OutputUsage,
}

/// The one terminal of a served call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub finish: Finish,
    /// None: the provider reported no usage. It is shown as unknown and never guessed.
    pub usage: Option<Usage>,
    /// The model that answered, in the provider's own words, when it said so.
    pub model_answered: Option<String>,
}

/// The closed list of failure classes a filler answers. The walk holds the one rule for each ([`FailureClass::after`]).
///
/// How the old engine's errors (old `crates/oneiron-model/src/llm/error.rs`) fall into it, for a filler that ports an
/// old transport: rate limited -> `RateLimited` (with `retry_after_secs`, `resets_at`); quota spent -> `QuotaSpent`
/// (with `spent`); server error, an unexpected frame, a stream that ended with an error -> `ServerError`; timeout ->
/// `Timeout`; a transport fault before the send -> `NotSent`; one after the send, and a cut stream -> `CutAfterSend`;
/// kept on the device, a world's route not admitted -> `RouteRefused`; auth -> `Auth`; a signed-out seat ->
/// `SeatSignedOut`; an empty response -> `Empty`; an invalid request, with or without its detail ->
/// `InvalidRequest`; a context window exceeded -> `ContextExceeded`; filtered content -> `ContentFiltered`; an
/// unsupported capability -> `Unsupported`. A health rest, hours and a denied budget were the old walk's and the
/// old admission's own: no filler answers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FailureClass {
    RateLimited,
    QuotaSpent,
    ServerError,
    Timeout,
    /// Nothing left this machine.
    NotSent,
    /// The route was not admitted (kept on the device, a world that is local-only). A client may try again.
    RouteRefused,
    Auth,
    /// The seat signed in by the vendor's own tool is signed out.
    SeatSignedOut,
    Empty,
    InvalidRequest,
    ContextExceeded,
    ContentFiltered,
    Unsupported,
    /// The request left and the answer was cut: whether it was served is not known.
    CutAfterSend,
}

/// What the walk does after a failure of a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AfterFailure {
    /// The next offer is tried.
    HandOn,
    /// The request itself failed: no offer would serve it. The call ends.
    EndCall,
    /// Whether the request was served is not known: nothing is sent again.
    NotKnown,
}

impl FailureClass {
    pub const ALL: [FailureClass; 14] = {
        use FailureClass::*;
        [RateLimited, QuotaSpent, ServerError, Timeout, NotSent, RouteRefused, Auth, SeatSignedOut, Empty, InvalidRequest, ContextExceeded, ContentFiltered, Unsupported, CutAfterSend]
    };

    /// Only a failure of the request itself ends a call; every other class hands on (old `models/walk.rs`,
    /// `ends_call`); a cut after the send is not known.
    pub fn after(self) -> AfterFailure {
        use FailureClass::*;
        match self {
            InvalidRequest | ContextExceeded | ContentFiltered | Unsupported => AfterFailure::EndCall,
            CutAfterSend => AfterFailure::NotKnown,
            RateLimited | QuotaSpent | ServerError | Timeout | NotSent | RouteRefused | Auth | SeatSignedOut | Empty => AfterFailure::HandOn,
        }
    }

    /// The class as a word of the pack: `model.failure.<class>`.
    pub fn word(self) -> Name {
        use crate::words::failure::*;
        use FailureClass::*;
        match self {
            RateLimited => RATE_LIMITED,
            QuotaSpent => QUOTA_SPENT,
            ServerError => SERVER_ERROR,
            Timeout => TIMEOUT,
            NotSent => NOT_SENT,
            RouteRefused => ROUTE_REFUSED,
            Auth => AUTH,
            SeatSignedOut => SEAT_SIGNED_OUT,
            Empty => EMPTY,
            InvalidRequest => INVALID_REQUEST,
            ContextExceeded => CONTEXT_EXCEEDED,
            ContentFiltered => CONTENT_FILTERED,
            Unsupported => UNSUPPORTED,
            CutAfterSend => CUT_AFTER_SEND,
        }
    }
}

/// What is spent when the class is `QuotaSpent` (old `SpentKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SpentKind {
    /// A usage window of a plan: it resets by itself.
    Window,
    /// Prepaid credit: it stays spent until somebody pays.
    Credit,
}

/// One failure of one attempt (old `RetryableLlmError` and `FatalLlmError`, as one class and its facts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub class: FailureClass,
    /// Seconds the provider asked the caller to wait, when it named them.
    pub retry_after_secs: Option<u64>,
    /// The reset moments the provider named, in seconds since 1970, at most [`bounds::RESETS`].
    pub resets_at: Vec<u64>,
    /// Set when the class is `QuotaSpent`.
    pub spent: Option<SpentKind>,
    /// The provider's code or stage for the failure (`overloaded_error`, `connect`): a word, never a part of the
    /// request or of an answer. At most [`bounds::NAME_BYTES`].
    pub detail: String,
}

impl Failure {
    /// A failure of a class with no further fact.
    pub fn of(class: FailureClass) -> Failure {
        Failure { class, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: String::new() }
    }
}

/// The answer of `model.slot.serve`: the ordered parts and then one terminal with the usage, or one failure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SlotAnswer {
    Served { parts: Vec<Part>, terminal: Terminal },
    Failed(Failure),
}

/// One model a filler serves on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelHere {
    /// The filler's own name for the model: an offer names it in `wire_model`.
    pub model: String,
    /// Loaded and able to answer now.
    pub ready: bool,
    pub kinds: Vec<CallKind>,
}

/// The answer of `model.slot.describe`: what this filler serves on this machine now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotDescribed {
    pub models: Vec<ModelHere>,
}

/// One event of an answer that comes in parts (old `LlmStreamEvent`). `part_id` names one part across its start,
/// its deltas and its end. A filler gives the whole answer as [`SlotAnswer`] today; these are the form of an answer
/// in parts when the core carries one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StreamEvent {
    TextStart { part_id: String },
    TextDelta { part_id: String, text: String },
    TextEnd { part_id: String, signature: Option<String> },
    ReasoningStart { part_id: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    ReasoningDelta { part_id: String, text: String },
    ReasoningEnd { part_id: String, signature: Option<String> },
    ToolCallStart { part_id: String, call_id: String, name: String },
    ToolCallDelta { part_id: String, input_fragment: String },
    /// `input` is JSON text.
    ToolCallEnd { part_id: String, call_id: String, name: String, input: String, signature: Option<String> },
    ToolResultStart { part_id: String, call_id: String },
    ToolResultDelta { part_id: String, output_fragment: String },
    /// `output` is JSON text.
    ToolResultEnd { part_id: String, call_id: String, output: String, is_error: bool },
    ImageStart { part_id: String, media_type: String },
    ImageDelta { part_id: String, data_fragment: String },
    ImageEnd { part_id: String, media_type: String, image: ImageContent },
    /// The one terminal: the whole message again, and the usage.
    Done { message: Message, terminal: Terminal },
    /// The one failure, in place of `Done`.
    Failed(Failure),
}

// ---------------------------------------------------------------------------------------------------------------
// The kinds of call, and the two attempt verbs
// ---------------------------------------------------------------------------------------------------------------

/// What a caller names to be bound to offers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Bind {
    /// A role of `model.roles` (`chat`, `compaction`).
    Role(String),
    /// A purpose of `model.purposes` (`extraction`), which names its role.
    Purpose(String),
}

/// The input of every kind of call (`model.generate` and the rest).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAsked {
    pub bind: Bind,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    /// As [`SlotRequest::params`].
    pub params: BTreeMap<String, String>,
    /// The JSON schema the reply must fit, as JSON text. A reply that does not fit is asked again, at most
    /// `model.schema.attempts` times, and only at an offer that is not a third party's.
    pub schema: Option<String>,
    /// The caller's one deadline for the call.
    pub deadline: Option<Moment>,
    /// Nobody waits on this work: when the payer's line refuses the hold, `model.when_unpaid` says what happens.
    pub nobody_waits: bool,
}

/// Where an offer's model runs (old `ModelLocality`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Locality {
    /// In a process on this machine: derived from the `model.here` rows, never typed in.
    OnDevice,
    /// The owner's own server.
    OwnServer,
    /// A provider's cloud.
    ThirdParty,
}

/// An offer the walk passed over, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedOver {
    pub offer: String,
    pub why: Unable,
}

/// Who served a call: no route, login, credential or seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedBy {
    pub offer: String,
    /// The model's name, as a field of its own: a reader of a thread may see which model answered a turn.
    pub model: String,
    pub locality: Locality,
    pub passed_over: Vec<PassedOver>,
    /// What the attempt cost in [`crate::UNIT_MICRO_USD`]: the reported usage at the offer's prices, or the quote
    /// when no usage was reported. None for an offer that is free or paid by a plan.
    pub cost: Option<u64>,
    /// The act of the attempt that served: its receipt names the settlement that paid it.
    pub attempt: Id,
}

/// The output of every kind of call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnswered {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub served: ServedBy,
}

/// The input of `model.attempt.free` and `model.attempt.paid`: one attempt at one offer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttemptAsked {
    pub offer: String,
    pub kind: CallKind,
    pub call: CallAsked,
}

/// The output of an attempt: the filler's answer, and what the walk needs to go on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttemptAnswered {
    pub answer: SlotAnswer,
    pub model: String,
    pub locality: Locality,
    /// As [`ServedBy::cost`].
    pub cost: Option<u64>,
    /// The id of this attempt's own act: its receipt is the one a settlement can be joined to.
    pub attempt: Id,
}

// ---------------------------------------------------------------------------------------------------------------
// The read of offers, and the choice
// ---------------------------------------------------------------------------------------------------------------

/// The input of `model.offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersAsked {
    pub bind: Bind,
    pub kind: CallKind,
}

/// Why an offer cannot serve, or was passed over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unable {
    /// The catalogue has no such offer, provider or model row.
    NotInCatalogue,
    /// It does not serve this kind of call.
    KindNotServed,
    /// It rests until this moment.
    Cooling { until: Moment, why: CooldownWhy },
    /// Its filler serves it on no machine that reported, or it is not ready there.
    NotReadyHere,
    /// The caller's own list of models (`model.agent.models`) does not hold its model.
    OutsideCallersModels,
    /// Its model retired.
    Retired,
    /// It is paid by use and the payer's line refused the hold.
    Unpaid,
    /// An attempt at it failed with this class.
    Failed(FailureClass),
}

/// An offer that can serve, in the order it would be tried.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAble {
    pub offer: String,
    pub model: String,
    pub provider: String,
    pub locality: Locality,
    pub paid: PaidBy,
}

/// The output of `model.offers`: for this caller and this place only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShown {
    /// The role the bind came to.
    pub role: String,
    pub able: Vec<OfferAble>,
    pub unable: Vec<PassedOver>,
}

/// One model put to the choice, with its description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelDescribed {
    pub model: String,
    pub description: String,
}

/// The input of `model.choose`: routing is by description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChooseAsked {
    pub task: String,
    pub models: Vec<ModelDescribed>,
}

/// The output of `model.choose`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    pub model: String,
    /// The reasoning effort chosen, as the model names it (`low`, `medium`, `high`); none when it names none.
    pub effort: Option<String>,
}

// ---------------------------------------------------------------------------------------------------------------
// The catalogue's rows (also the inputs of the `put` verbs)
// ---------------------------------------------------------------------------------------------------------------

/// How an offer is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PaidBy {
    /// Money leaves with each call: only `model.attempt.paid` may try it.
    Use,
    /// A plan with usage windows: a spent window is a cooldown and leads to no charge.
    Plan,
    Free,
}

/// How long a provider keeps a prompt cache warm (the old vendor list of `models/ladder/cache_warmth.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheWindows {
    /// Seconds a cached prefix stays warm after a call; 0: the provider keeps none.
    pub warm_secs: u64,
    /// Seconds of the longer window a caller can ask for; 0: none.
    pub long_warm_secs: u64,
    /// The most cache blocks one request may mark; 0: none.
    pub blocks: u32,
}

/// A row of `model.provider`, keyed by `name` and the place that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub name: String,
    /// The pack that fills `model.slot` for this provider.
    pub filler: Name,
    pub locality: Locality,
    pub host: Option<String>,
    pub base_path: String,
    pub login: Option<LoginHandle>,
    /// The codec of each kind of call it serves.
    pub codecs: BTreeMap<CallKind, String>,
    /// The limits it states: requests a minute, 0 for none stated.
    pub requests_a_minute: u64,
    pub cache: CacheWindows,
    /// Prepaid: when its credit is spent, every offer of it rests until an Owner clears it.
    pub prepaid: bool,
}

/// The price of each unit of a model, in [`crate::UNIT_MICRO_USD`] for a million tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices {
    pub input: u64,
    pub output: u64,
    /// Cached tokens at their own price.
    pub cache_read: u64,
    pub cache_write: u64,
    /// For one image made, one second of audio in and one second of audio out.
    pub image: u64,
    pub audio_in_second: u64,
    pub audio_out_second: u64,
}

/// One score of a model, with where it comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scored {
    pub name: String,
    /// The score in thousandths.
    pub milli: i64,
    pub source: String,
    /// The day it was measured, `YYYY-MM-DD`.
    pub date: String,
}

/// A row of `model.model`, keyed by `id` and the place that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    /// `family/name` or `family/name@revision`.
    pub id: String,
    pub kinds: Vec<CallKind>,
    /// It reads images, and it reads audio.
    pub takes_images: bool,
    pub takes_audio: bool,
    pub context_tokens: u64,
    pub max_output_tokens: u64,
    pub prices: Prices,
    /// Its description in four ranks, the shortest first: routing is by description.
    pub descriptions: [String; 4],
    pub scores: Vec<Scored>,
    /// The moment it retires; none when no day is known.
    pub retires_at: Option<Moment>,
}

/// A row of `model.offer`, keyed by `name` and the place that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub name: String,
    /// The id of its `model.model` row.
    pub model: String,
    /// The name of its `model.provider` row.
    pub provider: String,
    /// The provider's own name for the model.
    pub wire_model: String,
    pub kinds: Vec<CallKind>,
    pub paid: PaidBy,
}

/// A row of `model.season`, keyed by `name` and the place that wrote it: for each role an ordered list of offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Season {
    pub name: String,
    pub roles: BTreeMap<String, Vec<String>>,
    /// The season it replaced: the way back is this name as the value of the key `model.season`.
    pub replaced: Option<String>,
}

/// The input of a `remove` and of `model.cooldown.clear`: a row by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
}

/// The output of a `put`, a `remove`, `model.cooldown.clear` and the two jobs' verbs: counts, never words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowsChanged {
    pub put: u32,
    pub removed: u32,
}

/// Why an offer rests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CooldownWhy {
    /// A rate window: until the reset the provider named, or by the strikes when it named none.
    RateWindow,
    /// A plan's usage window is spent: until its reset.
    SpentWindow,
    /// Prepaid credit is spent: until an Owner clears it.
    SpentCredit,
    /// It failed and rests before one probe.
    Unhealthy,
}

/// A row of `model.cooldown`, keyed by its offer and the place of the act that wrote it. One writer a row; a reader
/// takes the longest. (The key gains the machine when a body is told which machine it runs on: request MR-1.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cooldown {
    pub offer: String,
    pub until: Moment,
    pub why: CooldownWhy,
    /// The refusals or failures in a row that the next rest's length counts.
    pub strikes: u32,
    /// After a health rest: the answers since it ended, and when the first came. Stable again after
    /// `model.health.stable_answers` of them over `model.health.stable_secs`.
    pub answers: u32,
    pub first_answer_at: Option<Moment>,
    /// The moment the one probe after a health rest went out; none when none is out.
    pub probe_since: Option<Moment>,
}

/// A row of `model.here`, keyed by its filler and the place of the report: what that filler serves on the machine
/// the report ran on; a reader takes the latest. (The key gains the machine when a body is told which machine it
/// runs on: request MR-1.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Here {
    pub filler: Name,
    pub models: Vec<ModelHere>,
    pub seen_at: Moment,
}
