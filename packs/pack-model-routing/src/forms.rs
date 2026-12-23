//! Every form the pack's verbs and its port carry. Encoded with postcard, fields in the order written here; a field
//! that is JSON (a tool's input, a schema, a parameter) travels as JSON TEXT in a `String`, because postcard carries
//! no free-form value. The core never reads these. The rows of the pack's tables are in `forms/rows.rs`.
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

pub use crate::continuation::{ContinuationReply, ContinuationRequest};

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
    /// [`super::CallAnsweredWithHost`]; its first bytes are a [`super::CallAnswered`].
    pub const CALL_ANSWERED: Name = Name::new("model.form.call_answered");
    /// [`super::AttemptAsked`].
    pub const ATTEMPT_ASKED: Name = Name::new("model.form.attempt_asked");
    /// [`super::AttemptAnsweredWithHost`]; its first bytes are an [`super::AttemptAnswered`].
    pub const ATTEMPT_ANSWERED: Name = Name::new("model.form.attempt_answered");
    /// [`super::OffersAsked`].
    pub const OFFERS_ASKED: Name = Name::new("model.form.offers_asked");
    /// [`super::OffersShown`].
    pub const OFFERS_SHOWN: Name = Name::new("model.form.offers_shown");
    /// [`super::Bound`].
    pub const BOUND: Name = Name::new("model.form.bound");
    /// [`super::ChooseAsked`].
    pub const CHOOSE_ASKED: Name = Name::new("model.form.choose_asked");
    /// [`super::ChosenWithHost`]; its first bytes are a [`super::Chosen`].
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
    /// [`super::HealReport`].
    pub const HEAL_REPORT: Name = Name::new("model.form.heal_report");
    /// [`super::HealCount`].
    pub const HEAL_COUNT: Name = Name::new("model.form.heal_count");
    /// [`super::ContinuationRequest`].
    pub const CONTINUATION: Name = Name::new("model.form.continuation");
    /// [`super::ContinuationReply`].
    pub const CONTINUATIONS: Name = Name::new("model.form.continuations");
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
    /// In an `Image` call: the mask of the reference image before it (the area to change). Never in an answer.
    ImageMask { media_type: String, image: ImageContent },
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

/// What the offer's model can take, as its `model.model` row says. A filler checks a request against it before it
/// builds one (the old rule of `oneiron-model`'s capabilities check); the pack copies the row and judges nothing.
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
    /// The model continues a trailing assistant message as its own answer (old `LlmCapability::AssistantPrefill`), so
    /// an interrupted reply resumes from its saved text.
    pub prefill: bool,
    /// The offer reads an assistant message's reasoning back as a field of its own, apart from its content (old
    /// `LlmCapability::ReasoningContentHistory`). It says how history is sent, never a request to reason: without it
    /// a filler sends that reasoning as ordinary text content.
    pub reasoning_history: bool,
    /// The provider row's own ceiling of output tokens, 0 for none stated: a filler sends the lower of this and the
    /// caller's figure, and sends this one also when the caller asked none (old `models/output_cap.rs`).
    pub provider_max_output_tokens: u64,
}

impl ModelLimits {
    pub fn of(model: &Model) -> ModelLimits {
        let can = |ability: ModelAbility| model.abilities.contains(&ability);
        ModelLimits {
            streaming: can(ModelAbility::Streaming),
            tool_calling: can(ModelAbility::ToolCalling),
            tool_results: can(ModelAbility::ToolResults),
            image_input: model.takes_images,
            audio_input: model.takes_audio,
            json_response: can(ModelAbility::JsonResponse),
            reasoning: can(ModelAbility::Reasoning),
            context_tokens: model.context_tokens,
            max_output_tokens: model.max_output_tokens,
            prefill: can(ModelAbility::Prefill),
            reasoning_history: can(ModelAbility::ReasoningHistory),
            provider_max_output_tokens: 0,
        }
    }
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
    /// What the offer's model can take, from its row.
    pub limits: ModelLimits,
    /// In a `Speak` call: the voice, by the provider's own name for it (never with the provider's name before it:
    /// the hub cuts that off). None: the provider's default.
    pub voice: Option<String>,
    /// The raw spellings of a typed control that this model's abilities admit ([`raw_controls_admitted`]): a filler
    /// forwards no other raw spelling of a tool or of a JSON reply, from `params` or from `provider_options`.
    pub raw_controls: Vec<String>,
}

/// The raw spellings of a tool declaration or choice, by the names the OpenAI-compatible, Anthropic and Gemini wires
/// read (old `crates/oneiron-model/src/llm/catalog.rs`, `raw_control_capability`): each needs tool calling. A
/// provider cache reference may carry tools the request cannot see, so it needs tool calling too.
pub const RAW_TOOL_CONTROLS: [&str; 10] = ["tools", "tool_choice", "functions", "function_call", "parallel_tool_calls", "mcp_servers", "toolConfig", "tool_config", "cachedContent", "cached_content"];

/// The raw spellings of a JSON reply or its schema: each needs the JSON response ability.
pub const RAW_JSON_CONTROLS: [&str; 8] = ["structured_outputs", "output_format", "guided_json", "json_schema", "responseSchema", "response_schema", "responseJsonSchema", "response_json_schema"];

/// The ability a raw parameter needs of the offer's model, by its name and its value as JSON text (old
/// `raw_control_capability`): a raw spelling of a typed control needs the ability the typed field needs. `None`: the
/// parameter is no such spelling, or its value asks for plain text.
pub fn raw_control_needs(name: &str, value: &str) -> Option<ModelAbility> {
    let value = || serde_json::from_str::<serde_json::Value>(value).unwrap_or(serde_json::Value::Null);
    let json = |asks: bool| asks.then_some(ModelAbility::JsonResponse);
    match name {
        name if RAW_TOOL_CONTROLS.contains(&name) => Some(ModelAbility::ToolCalling),
        name if RAW_JSON_CONTROLS.contains(&name) => Some(ModelAbility::JsonResponse),
        "response_format" => json(value().get("type").and_then(serde_json::Value::as_str) != Some("text")),
        "output_config" => json(value().get("format").is_some()),
        "responseMimeType" | "response_mime_type" => json(value().as_str() != Some("text/plain")),
        _ => None,
    }
}

/// The raw spellings a model of these limits is admitted, whatever their value: what a request names for its filler.
pub fn raw_controls_admitted(limits: &ModelLimits) -> Vec<String> {
    let tools = RAW_TOOL_CONTROLS.iter().filter(|_| limits.tool_calling);
    tools.chain(RAW_JSON_CONTROLS.iter().filter(|_| limits.json_response)).map(|name| name.to_string()).collect()
}

/// The parameter that names, as a JSON array of names, the parameters only a model on the owner's own server or on
/// this device is sent (an answer cap, sampling). It never reaches a filler itself. TODAY NO FILLER IS SENT THEM: no
/// route of a fill is attested (need G35), so every attempt strips them as for a third party.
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
    /// A part of the request failed and the rest answered (a rerank's batch: old `models/rerank.rs`): the failure of
    /// that part. The parts given are those that answered; a score names its document by its index. None: whole.
    pub partial: Option<Failure>,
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
    /// The filler says of its own entry for `serve` that the Gate keeps no answer of it: the entry is a read, or a
    /// write declared with its answer not kept. Only such a filler is asked by the verbs off the record.
    pub serve_keeps_no_answer: bool,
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
    /// A role narrowed to the models its caller names, in the caller's order (the models a run's resolved context
    /// asks for): the role's own offers of those models and no other, each judged as every bound offer is. An empty
    /// list admits NONE: a caller with no list of its own names the role alone.
    Scoped { role: String, models: Vec<String> },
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
    /// Nobody waits on this work. No rule reads it while the paid path is closed: what happens when the payer's line
    /// does not hold the quote is a key's to say, and that key returns with the paid path.
    pub nobody_waits: bool,
    /// In a `Speak` call: the voice. `<provider>/<voice>`, where `<provider>` is the name of a provider's row in the
    /// catalogue and `<voice>` the provider's own name for the voice: the walk asks only offers of that provider,
    /// and the filler is handed `<voice>` ([`SlotRequest::voice`]). A voice that names no provider of the catalogue
    /// is handed on as it is, and the walk stays at the provider of the first offer it asks. None: the provider's
    /// default voice, and the walk is not kept at one provider.
    pub voice: Option<String>,
}

/// What an attempt hands the filler at `model.slot`'s `serve`: the [`SlotRequest`], then the name of the route the
/// request leaves by ([`route_name_of`] its offer), so the core can bind the route it judges. Its bytes are the
/// `SlotRequest`'s with the name after them: a filler that reads a `SlotRequest` alone reads the same request. The
/// name is the catalogue's, never a row's key or a word of the person. NAMES[model-wire]: read this form to hear the
/// route.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotRequestOnRoute {
    pub request: SlotRequest,
    pub route_name: String,
}

/// Where an offer's model runs (old `ModelLocality`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Locality {
    /// In a process on this machine: derived (the provider's row has no host), never typed in. It names the offer
    /// and orders `model.prefer_local`; it is NO proof of where a request goes (an installed filler may hold an
    /// outside port of its own), so it gives neither the schema re-ask nor an own-server-only parameter (need G35).
    OnDevice,
    /// The owner's own server. No rule reads it today: a provider's row with a host is a third party for every
    /// rule until the Gate attests the route a request left by.
    OwnServer,
    /// A provider's cloud.
    ThirdParty,
}

/// The words of the Gate that refuse a fill at its door, BEFORE the filler's entry ran: the port names no such
/// filler, the pack is not installed or is halted, the calling verb lists no such operation, the caller holds no
/// power for the entry. They are the ONLY refusals of a fill that prove nothing was handed to the filler.
pub const FILL_REFUSED_BEFORE_ITS_ENTRY: [&str; 7] =
    ["gate.port_names_no_filler", "gate.not_a_filler", "gate.port_operation_not_declared", "gate.nested_too_deep", "pack.not_installed", "pack.route_halted", "grant.missing_power"];

/// The words of the scope that refuse a fill at the same door: the caller is no member of the place, or its role
/// lacks the power. A refused route, which a client may try again.
pub const FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY: [&str; 2] = ["scope.not_a_member", "scope.role_lacks_power"];

impl FailureClass {
    /// The class of an attempt whose filler's act was refused with this word. ONLY a word listed above proves that
    /// nothing left: the next offer may be tried. Every other word (a word of the filler's own, `secret.answer_withheld`,
    /// which comes after the provider was reached, a read whose end is not known, a word this build does not know) is
    /// an end that is NOT KNOWN: the call ends and nothing goes to a next offer.
    pub fn of_refused_fill(word: &str) -> FailureClass {
        match word {
            word if FILL_REFUSED_BEFORE_ITS_ENTRY.contains(&word) => FailureClass::NotSent,
            word if FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY.contains(&word) => FailureClass::RouteRefused,
            _ => FailureClass::CutAfterSend,
        }
    }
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
    /// The model the provider SAID answered, when it said so (old `models/served.rs`): beside `model`, never in its
    /// place. Usage is accounted to `model`, the model the binding admitted (old FIX 8314).
    pub model_answered: Option<String>,
}

/// The output of every kind of call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnswered {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub served: ServedBy,
    /// As [`Terminal::partial`]: a part of the request failed, with this failure, and the rest answered.
    pub partial: Option<Failure>,
}

/// The output of every kind of call as its verb gives it: the five fields of [`CallAnswered`], which other packs read and
/// write in full, then where the call ran. Its bytes are the `CallAnswered`'s with the host after them: a reader of that
/// form alone reads the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnsweredWithHost {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub served: ServedBy,
    /// As [`CallAnswered::partial`].
    pub partial: Option<Failure>,
    /// Where the call ran, whether its role is kept on this machine or not: the host the offer's provider names, or none
    /// beside [`Locality::OnDevice`], which is this machine. None beside another locality: an answer the Gate kept from
    /// before the host was said. It is the row's word at the run that answered, as the locality is, and no proof of a
    /// route (need G35).
    pub host: Option<String>,
}

/// The input of `model.attempt.free` and `model.attempt.paid`: one attempt at one offer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttemptAsked {
    pub offer: String,
    pub kind: CallKind,
    pub call: CallAsked,
    /// The caller does not wait for a filler whose entry is held for a person's yes: the attempt ends REFUSED as a
    /// refused route, and the Gate ends the held fill and withdraws its ask with it. Not set (a walk's attempts
    /// too): the attempt waits on the held entry, bound to the offer's row as it stands, and is handed its answer
    /// after the yes.
    pub ends_when_held: bool,
}

/// An attempt as its verb reads it: the four fields of [`AttemptAsked`], which other packs write in full, then the
/// mark of a rung. The bytes of an attempt that is no rung are the bytes of its `AttemptAsked`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RungAsked {
    pub offer: String,
    pub kind: CallKind,
    pub call: CallAsked,
    /// As [`AttemptAsked::ends_when_held`].
    pub ends_when_held: bool,
    /// This attempt is a rung of a WALK: it is never served by an offer that is marked as an outside agent at the
    /// moment of the rung, whatever the walk's binding listed (`model.offer_outside_agent`), and its fill is bound to
    /// the place's fill turn where one stands. The hub's walk sets it for every rung; a caller who sets it narrows
    /// its own attempt. Left out of the bytes when not set: an `AttemptAsked` is an attempt of the caller's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rung_of_walk: bool,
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

/// The output of an attempt as its verb gives it: the five fields of [`AttemptAnswered`], then the host of the offer that
/// was asked. Its bytes are the `AttemptAnswered`'s with the host after them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttemptAnsweredWithHost {
    pub answer: SlotAnswer,
    pub model: String,
    pub locality: Locality,
    /// As [`ServedBy::cost`].
    pub cost: Option<u64>,
    /// As [`AttemptAnswered::attempt`].
    pub attempt: Id,
    /// As [`CallAnsweredWithHost::host`].
    pub host: Option<String>,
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
    /// An attempt at it failed with this class. `RouteRefused` is also said of an offer nothing was sent to: its role is
    /// kept on this machine and its provider names a host ([`crate::keys::LOCAL_ONLY`]).
    Failed(FailureClass),
    /// It is paid by use, and a paid request cannot be sent and answered inside its act yet (`model.paid_not_carried`).
    PaidNotCarried,
    /// The call is off the record and this offer's filler has not said that its entry keeps no answer
    /// (`model.answer_kept`): it is not asked.
    AnswerKept,
    /// Its row is marked as an outside agent ([`OfferRow::outside_agent`]): a walk hands it no call and takes no answer
    /// of it; an attempt that names it is served. IN A WALK'S RECORD OF THE OFFERS IT PASSED OVER this reason does not
    /// always mean that the offer was handed nothing. It also stands for an offer a request LEFT for, whose answer
    /// was not taken: the offer was marked while the rung's fill was held, by a change that did not end the held fill
    /// (one that arrived from another machine of the vault: the need MR-10), and the yes sent the request made before
    /// the mark. The form has no reason of its own for a request that left; its next version gets one.
    OutsideAgent,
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

/// The route an able offer's requests leave by, as `model.offers` shows it. A route is an OFFER. The pack names
/// no level: what may leave by a route is the core's Setting, keyed by the route.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferRoute {
    pub offer: String,
    /// [`route_name_of`] the offer.
    pub route_name: String,
    /// The host its requests go to, from its provider's row; None: a model on this machine.
    pub host: Option<String>,
}

/// The first segments of every route's name: `model.route.<offer's name>`.
pub const ROUTE_NAME_PREFIX: &str = "model.route.";

/// The name of the route an offer's requests leave by: `model.route.<offer's name>`, one per offer. Empty when the
/// offer's name forms no name (`a-z`, `0-9`, `_`, `-`, joined by `.`).
pub fn route_name_of(offer: &str) -> String {
    Name::parse(&format!("{ROUTE_NAME_PREFIX}{offer}")).map(|name| name.as_str().to_string()).unwrap_or_default()
}

/// The answer of `model.offers` as far as its routes: what it showed before 0.3.0, then the route of each able offer in
/// the same order. Its bytes are the [`OffersShown`]'s with the routes after them: a reader of `OffersShown` alone reads
/// the same. The whole answer is [`OffersWithContexts`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShownOnRoutes {
    pub offers: OffersShown,
    pub routes: Vec<OfferRoute>,
}

impl OffersShownOnRoutes {
    /// Reads an answer of `model.offers` WHOLE, as far as this form goes: these bytes and nothing after them (an answer
    /// from before the contexts), or these bytes and then exactly one context for each able offer. `None` for any other
    /// end: a reader that takes no byte it does not know stays as strict as it was.
    pub fn read_whole(answer: &[u8]) -> Option<OffersShownOnRoutes> {
        let (shown, after) = postcard::take_from_bytes::<OffersShownOnRoutes>(answer).ok()?;
        if !after.is_empty() {
            let (contexts, []) = postcard::take_from_bytes::<Vec<u64>>(after).ok()? else {
                return None;
            };
            if contexts.len() != shown.offers.able.len() {
                return None;
            }
        }
        Some(shown)
    }
}

/// The answer of `model.offers`: the offers on their routes, then the context room of each able offer's model, in tokens
/// and in the same order. One figure for each able offer, also where two offers name one model, and none for an offer
/// passed over. A figure is [`Model::context_tokens`] of the model's row in force for this act, the number an attempt at
/// that offer hands its filler ([`ModelLimits::context_tokens`]): 0 where the row states none, and no other number is put
/// in its place. It tells a caller what its request has to fit and chooses nothing: which offer a call goes to stays the
/// walk's. Its bytes are the [`OffersShownOnRoutes`]'s with the figures after them, so a reader of that form alone, or of
/// [`OffersShown`] alone, reads the same; `model.bind` answers [`Bound`], which carries none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersWithContexts {
    pub offers: OffersShownOnRoutes,
    pub contexts: Vec<u64>,
}

/// The output of `model.offers`: for this caller and this place only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShown {
    /// The role the bind came to.
    pub role: String,
    pub able: Vec<OfferAble>,
    pub unable: Vec<PassedOver>,
}

/// The answer of `model.bind`: what `model.offers` shows, and the moment of the bind. The Gate keeps it with the act
/// that bound, so a run again of that act is handed the SAME moment: a walk tests its call's deadline against it.
/// Names and a moment: no word of content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    /// The moment of the act that bound: the first run's.
    pub at: Moment,
    pub offers: OffersShown,
    /// The provider of the role's FIRST bound offer for this kind of call and this caller, able now or passed over
    /// for what this machine says of it: the one provider a voice that names none is a voice of. Left out of the
    /// bytes when it is not known (that offer has no row), as in an answer kept from before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_provider: Option<String>,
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

/// The output of `model.choose` as its verb gives it: the two fields of [`Chosen`], then where its question was answered. Its
/// bytes are the `Chosen`'s with the two after them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenWithHost {
    pub model: String,
    /// As [`Chosen::effort`].
    pub effort: Option<String>,
    /// As [`ServedBy::locality`].
    pub locality: Locality,
    /// As [`CallAnsweredWithHost::host`].
    pub host: Option<String>,
}

mod rows;
pub use rows::*;

/// Walks every form the declaration names (its verbs' and its slot port's), once each, with the Rust type its bytes
/// are: the type each name's line in [`names`] gives (the FormWalker seam, `core_pack_api::forms`).
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<()>(names::NOTHING);
    w.form::<SlotRequest>(names::SLOT_REQUEST);
    w.form::<SlotAnswer>(names::SLOT_ANSWER);
    w.form::<SlotDescribed>(names::SLOT_DESCRIBED);
    w.form::<CallAsked>(names::CALL_ASKED);
    w.form::<CallAnsweredWithHost>(names::CALL_ANSWERED);
    w.form::<AttemptAsked>(names::ATTEMPT_ASKED);
    w.form::<AttemptAnsweredWithHost>(names::ATTEMPT_ANSWERED);
    w.form::<OffersAsked>(names::OFFERS_ASKED);
    w.form::<OffersShown>(names::OFFERS_SHOWN);
    w.form::<Bound>(names::BOUND);
    w.form::<ChooseAsked>(names::CHOOSE_ASKED);
    w.form::<ChosenWithHost>(names::CHOSEN);
    w.form::<Provider>(names::PROVIDER);
    w.form::<Model>(names::MODEL);
    w.form::<Offer>(names::OFFER);
    w.form::<Season>(names::SEASON);
    w.form::<Named>(names::NAMED);
    w.form::<RowsChanged>(names::ROWS_CHANGED);
    w.form::<HealReport>(names::HEAL_REPORT);
    w.form::<HealCount>(names::HEAL_COUNT);
    w.form::<ContinuationRequest>(names::CONTINUATION);
    w.form::<ContinuationReply>(names::CONTINUATIONS);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}

#[cfg(test)]
mod host_of_an_answer {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    fn bytes<T: Serialize>(form: &T) -> Vec<u8> {
        postcard::to_allocvec(form).expect("plain data")
    }

    /// Other packs keep copies of these answers as they were: where a call ran stands after those very bytes.
    #[test]
    fn the_host_follows_the_bytes_of_the_answer_before_it() {
        let (attempt, model) = (
            Id::of(Purpose::new("model.test"), &[b"attempt"]),
            "family/one".to_string(),
        );
        for (locality, host) in [
            (Locality::OnDevice, None),
            (Locality::ThirdParty, Some("p.example.com".to_string())),
        ] {
            let served = ServedBy {
                offer: "offer".into(),
                model: model.clone(),
                locality,
                passed_over: Vec::new(),
                cost: None,
                attempt,
                model_answered: None,
            };
            let (parts, finish, usage) = (
                vec![Part::Vector { values: vec![0.5] }],
                Finish::Stop,
                Some(Usage::default()),
            );
            let partial = Some(Failure::of(FailureClass::Empty));
            let before = CallAnswered {
                parts: parts.clone(),
                finish: finish.clone(),
                usage,
                served: served.clone(),
                partial: partial.clone(),
            };
            let after = CallAnsweredWithHost {
                parts,
                finish,
                usage,
                served,
                partial,
                host: host.clone(),
            };
            assert_eq!(bytes(&after), bytes(&(before, &host)));

            let answer = SlotAnswer::Failed(Failure::of(FailureClass::Empty));
            let before = AttemptAnswered {
                answer: answer.clone(),
                model: model.clone(),
                locality,
                cost: None,
                attempt,
            };
            let after = AttemptAnsweredWithHost {
                answer,
                model: model.clone(),
                locality,
                cost: None,
                attempt,
                host: host.clone(),
            };
            assert_eq!(bytes(&after), bytes(&(before, &host)));

            let before = Chosen {
                model: model.clone(),
                effort: Some("high".into()),
            };
            let after = ChosenWithHost {
                model: model.clone(),
                effort: Some("high".into()),
                locality,
                host: host.clone(),
            };
            assert_eq!(bytes(&after), bytes(&(before, locality, &host)));
        }
    }
}

#[cfg(test)]
mod offers_answer {
    use super::*;
    use proptest::prelude::*;
    use serde::de::DeserializeOwned;

    /// As a caller reads a form off the front of an answer: what follows it is left where it is.
    fn front<T: DeserializeOwned>(answer: &[u8]) -> Option<T> {
        postcard::from_bytes(answer).ok()
    }

    fn shown(able: usize, unable: usize) -> OffersShownOnRoutes {
        let name = |at: usize| format!("offer-{at}");
        let able = (0..able).map(name);
        let offer = |offer: String| OfferAble {
            offer,
            model: "family/one".into(),
            provider: "p".into(),
            locality: Locality::ThirdParty,
            paid: PaidBy::Free,
        };
        let route = |offer: String| OfferRoute {
            route_name: route_name_of(&offer),
            offer,
            host: Some("p.example.com".into()),
        };
        let passed = |at: usize| PassedOver {
            offer: format!("gone-{at}"),
            why: Unable::NotReadyHere,
        };
        OffersShownOnRoutes {
            offers: OffersShown {
                role: "chat".into(),
                able: able.clone().map(offer).collect(),
                unable: (0..unable).map(passed).collect(),
            },
            routes: able.map(route).collect(),
        }
    }

    proptest! {
        /// For any answer: the contexts stand after bytes no reader from before them sees change, an answer from
        /// before them still reads as what it was and never as one with contexts, and a reader that takes only a
        /// whole answer takes these two and no other end.
        #[test]
        fn the_contexts_follow_the_bytes_of_the_answer_before_them(
            contexts in proptest::collection::vec(any::<u64>(), 0..6),
            unable in 0usize..3,
            byte in any::<u8>(),
        ) {
            let before = shown(contexts.len(), unable);
            let old = postcard::to_allocvec(&before).expect("plain data");
            let answer = OffersWithContexts { offers: before.clone(), contexts: contexts.clone() };
            let new = postcard::to_allocvec(&answer).expect("plain data");
            prop_assert_eq!(&new[..old.len()], &old[..]);
            prop_assert_eq!(front(&new), Some(answer));
            prop_assert_eq!(front(&new), Some(before.clone()));
            prop_assert_eq!(front(&new), Some(before.offers.clone()));
            prop_assert_eq!(front::<OffersWithContexts>(&old), None);

            for whole in [&old, &new] {
                prop_assert_eq!(OffersShownOnRoutes::read_whole(whole), Some(before.clone()));
            }
            let with = |contexts: Vec<u64>| {
                let after = postcard::to_allocvec(&contexts).expect("plain data");
                [old.clone(), after].concat()
            };
            let one_more = with([contexts.clone(), vec![1]].concat());
            let a_byte_after = [new.clone(), vec![byte]].concat();
            let (cut, old_cut) = (&new[..new.len() - 1], &old[..old.len() - 1]);
            for no_answer in [&one_more[..], &a_byte_after, cut, old_cut] {
                // With no able offer the contexts are one byte: cut, the answer is the one before them.
                let is_old = no_answer == old;
                prop_assert_eq!(OffersShownOnRoutes::read_whole(no_answer).is_some(), is_old);
            }
        }
    }
}
