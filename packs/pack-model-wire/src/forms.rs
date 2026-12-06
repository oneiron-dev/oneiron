//! The forms the wires speak: the two ports they fill, spelled again from their names files (a pack's crate cannot
//! name another pack's), the row of the Responses chain, and the names of the forms each wire declares.
//!
//! ENCODING: postcard, fields in the order written, enum variants numbered in the order written (from 0). A field
//! that is JSON travels as JSON text in a `String`. A test compares one request and one answer byte for byte.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the forms. The port's forms are the offering pack's names; each wire's own forms sit under it.
pub mod names {
    use core_pack_api::base::register::Name;
    // NAMES[model-routing]
    pub const SLOT_REQUEST: Name = Name::new("model.form.slot_request");
    pub const SLOT_ANSWER: Name = Name::new("model.form.slot_answer");
    pub const NOTHING: Name = Name::new("model.form.nothing");
    pub const SLOT_DESCRIBED: Name = Name::new("model.form.slot_described");
    // NAMES[agent-voices]
    pub const CLONE_MAKE: Name = Name::new("agentvoice.form.clone_make");
    pub const CLONE_MADE: Name = Name::new("agentvoice.form.clone_made");
    pub const CLONE_LOOK: Name = Name::new("agentvoice.form.clone_look");
    pub const CLONE_SEEN: Name = Name::new("agentvoice.form.clone_seen");
    pub const CLONE_DELETE: Name = Name::new("agentvoice.form.clone_delete");
    pub const CLONE_DELETED: Name = Name::new("agentvoice.form.clone_deleted");
    /// The last segments of a wire's own forms (`<pack>.form.<last>`): the frame of an outside request and its answer.
    pub const REQUEST_FRAME: &str = "form.request_frame";
    pub const FAR_ANSWER: &str = "form.far_answer";
}

// ---------------------------------------------------------------------------------------------------------------
// NAMES[model-routing]: the port `model.slot`, from `shared/names/model-routing.md` section 1.
// ---------------------------------------------------------------------------------------------------------------

/// The login a request uses: ids of the kept login, never a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginHandle {
    pub login: Id,
    pub account: Id,
}

/// The kind of call a request asks a filler for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

/// Where the call goes: the provider's name, the filler's codec for this kind of call, the host and base path,
/// the kept login's ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub provider: String,
    /// `anthropic.messages`, `openai.responses`, `openai.chat`, `gemini.generate`, `local`, or a codec of this crate.
    pub codec: String,
    pub host: Option<String>,
    pub base_path: String,
    pub login: Option<LoginHandle>,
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

/// One part of a message: the same shape in a request and in an answer, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Part {
    Text { text: String, signature: Option<String> },
    Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    /// `input` is JSON text.
    ToolCall { call_id: String, name: String, input: String, signature: Option<String> },
    /// `output` is JSON text.
    ToolResult { call_id: String, output: String, is_error: bool },
    Image { media_type: String, image: ImageContent },
    /// `data` is standard base64.
    Audio { media_type: String, data: String },
    Vector { values: Vec<f32> },
    /// `index` counts from 0 among the messages after the first.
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
    /// JSON text.
    pub input_schema: String,
}

/// The request of `model.slot.serve`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotRequest {
    pub kind: CallKind,
    /// The provider's own name for the model (the offer's `wire_model`).
    pub model: String,
    pub route: Route,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    /// Wire-neutral (`temperature`, `max_output_tokens`, `reasoning_effort`), value = JSON text.
    pub params: BTreeMap<String, String>,
    /// By provider name, value = JSON text.
    pub provider_options: BTreeMap<String, String>,
    /// JSON schema the reply must fit, JSON text.
    pub schema: Option<String>,
    /// The one deadline of the call.
    pub deadline: Option<Moment>,
    /// What the offer's model can take, copied from its row of the catalogue.
    pub limits: ModelLimits,
    /// A Speak call's voice, by the provider's own name; none: the provider's default.
    pub voice: Option<String>,
    /// The raw spellings of a typed control (a tool, a JSON reply) that this model's abilities admit (old
    /// `admit_raw_controls` of `oneiron-model/src/llm/catalog.rs`): no other raw spelling of one is forwarded.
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

impl Finish {
    /// Old `provider_finish_reason`: a provider's own finish reason, as the provider sent it; one that begins with an
    /// engine-authored prefix (`fallback:`, `authored:`) is stored behind `provider:`, so no reader takes it as
    /// authored. The one place every codec names a provider's reason through.
    pub fn of_provider(name: &str) -> Finish {
        let authored = name.starts_with("fallback:") || name.starts_with("authored:");
        Finish::Other { name: if authored { format!("provider:{name}") } else { name.to_owned() } }
    }
}

/// Cached tokens are lines of their own.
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

/// The one terminal after the parts. `usage: None` = the provider reported none (never guessed).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub finish: Finish,
    pub usage: Option<Usage>,
    /// The name the provider echoed. The usage is accounted to the model ADMITTED (the request's `model`), never to
    /// this echo (old FIX 8314): the offering pack binds it, and the caller sees both names.
    pub model_answered: Option<String>,
    /// Some: a part of the request failed with this failure and the rest answered (a rerank's batch); none: the
    /// answer is whole.
    pub partial: Option<Failure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpentKind {
    Window,
    Credit,
}

/// The closed list of failure classes, in the order of the names file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

#[cfg(test)]
impl FailureClass {
    /// Every class, in the order of the names file.
    pub const ALL_FOR_TESTS: [FailureClass; 14] = {
        use FailureClass::*;
        [RateLimited, QuotaSpent, ServerError, Timeout, NotSent, RouteRefused, Auth, SeatSignedOut, Empty, InvalidRequest, ContextExceeded, ContentFiltered, Unsupported, CutAfterSend]
    };
}

/// The most reset moments a failure carries (names file, section 4).
pub const RESETS_MAX: usize = 8;
/// The most bytes of a failure's detail (names file, section 1).
pub const DETAIL_MAX_BYTES: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub class: FailureClass,
    /// What the provider asked to wait.
    pub retry_after_secs: Option<u64>,
    /// Reset moments it named, seconds since 1970, at most [`RESETS_MAX`].
    pub resets_at: Vec<u64>,
    /// Set when class = QuotaSpent.
    pub spent: Option<SpentKind>,
    /// The provider's code or stage, at most [`DETAIL_MAX_BYTES`]; NEVER a part of the request or answer.
    pub detail: String,
}

impl Failure {
    /// A failure of a class with no further fact.
    pub fn of(class: FailureClass) -> Failure {
        Failure { class, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: String::new() }
    }
}

/// The answer of `model.slot.serve`: the ordered parts and one terminal, or one failure.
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

/// The answer of `model.slot.describe`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotDescribed {
    pub models: Vec<ModelHere>,
    /// True: the Gate keeps no answer of this filler's `serve` entry (a read, or a write declared
    /// `answer_not_kept`). Only then does the offering pack hand it a call off the record.
    pub serve_keeps_no_answer: bool,
}

/// The form of an answer in parts, for when the core carries one (need G42). A wire answers the whole
/// [`SlotAnswer`] today; the stream codecs read a provider's events into these before they are gathered.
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
    ToolCallEnd { part_id: String, call_id: String, name: String, input: String, signature: Option<String> },
    ToolResultStart { part_id: String, call_id: String },
    ToolResultDelta { part_id: String, output_fragment: String },
    ToolResultEnd { part_id: String, call_id: String, output: String, is_error: bool },
    ImageStart { part_id: String, media_type: String },
    ImageDelta { part_id: String, data_fragment: String },
    ImageEnd { part_id: String, media_type: String, image: ImageContent },
    Done { message: Message, terminal: Terminal },
    Failed(Failure),
}

// ---------------------------------------------------------------------------------------------------------------
// NAMES[agent-voices]: the port `agentvoice.cloner`, from `shared/names/agent-voices.md`.
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub media_type: String,
    pub audio: Vec<u8>,
    pub words: String,
}

/// The provider's own verification of a voice, relayed as it is (the ruling of Tue 1 Dec 2026: the vendor carries
/// its check; this wire adds none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetState {
    Making,
    Awaiting,
    Verified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMake {
    /// The make's act id: the provider finds the voice again by it.
    pub act: Id,
    pub provider: Name,
    /// The route and login handle the make's input named (the port's `ProviderRoute`, field by field this crate's
    /// [`Route`]): where the filler sends, signed in with the login named by its handle only.
    pub route: Route,
    pub name: String,
    pub language: String,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMade {
    pub provider_voice_id: Option<String>,
    pub state: TargetState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneLook {
    pub act: Id,
    pub provider: Name,
    /// The make's own route, kept in the caller's pointer.
    pub route: Route,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloneSeen {
    Made { provider_voice_id: String, state: TargetState },
    /// Only where the provider documents it as proof.
    NotThere,
    CannotTell,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDelete {
    pub provider: Name,
    /// The make's own route, kept in the caller's pointer.
    pub route: Route,
    pub provider_voice_id: String,
    /// The drop's act id: the delete's end is told under it (`agentvoice.cloner.told`).
    pub act: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDeleted {
    pub deleted: bool,
}

/// A row of `wire_speech_hosted.clone_sent`: the offerer's act id of a make or a delete journalled to leave at the
/// commit, until the core tells its end. No content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneSent {
    pub act: Id,
}

/// Which request of this filler a told end is of (`agentvoice.cloner.told`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToldOf {
    Made,
    Deleted,
}

/// `agentvoice.cloner.told`: the end of a make or a delete that left after its act's commit. `act` is the make's
/// (`CloneMake::act`) or the drop's (`CloneDelete::act`); `word`, when not done, a name; empty when done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneTold {
    pub act: Id,
    pub what: ToldOf,
    pub done: bool,
    pub provider_voice_id: Option<String>,
    pub word: String,
}

// ---------------------------------------------------------------------------------------------------------------
// This crate's own row.
// ---------------------------------------------------------------------------------------------------------------

/// The row of `wire_responses.chain`: where one run stands at one provider. It holds no content: the provider's id
/// of the earlier answer and the moment it answered. Written by name (`Draft::in_form`): a field may be added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainRow {
    /// The provider's id of the earlier answer (`previous_response_id`).
    pub provider_answer_id: String,
    /// When that answer came.
    pub answered_at: Moment,
}

// ---------------------------------------------------------------------------------------------------------------
// What every codec names: the request it shapes, the reply it reads, its one error type, what the model takes.
// The old engine's part and error types (`oneiron-model/src/llm/{protocol,error,call,catalog}.rs`) become these:
// a codec builds from a [`SlotRequest`] and answers [`Part`]s, a [`Terminal`] and [`StreamEvent`]s; every error
// it names is a [`Failure`] of the closed list.
// ---------------------------------------------------------------------------------------------------------------

/// What a codec returns: a value, or one failure of the closed list.
pub type WireResult<T> = Result<T, Failure>;

/// One request a codec shapes: the parts of the core's `RequestFrame` a wire chooses. The host and the kept login
/// are the route's, and the spine adds them; a codec never names an authorization header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireRequest {
    pub method: String,
    /// The path AFTER the route's base path (`/chat/completions`, `/messages`, `/models/<model>:generateContent`):
    /// the spine puts `Route::base_path` before it.
    pub path: String,
    /// The query, as pairs in the order they are sent.
    pub query: Vec<(String, String)>,
    /// The request's own headers (a version header, a content type). Never the login's.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// One answer a codec reads: the status, the headers (lower-case names) and the body, as the far side sent them.
#[derive(Clone, Copy, Debug)]
pub struct WireReply<'a> {
    pub status: u16,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

/// What the model of a call can take: the check a request passes before it is built (old `LlmCatalogEntry` and its
/// `LlmCapability` list). NAMES[model-routing]: a field of the port's request since its names of commit 1d3e86e4;
/// all false and 0 when the offer's model row is not in the catalogue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    /// A last assistant message starts the model's reply.
    pub prefill: bool,
    /// Earlier reasoning parts may be sent back to the model.
    pub reasoning_history: bool,
    /// The provider row's own ceiling of output tokens, 0 = none stated: the lower of it and the caller's figure
    /// is sent, and it is sent also when the caller asked none (old `models/output_cap.rs`).
    pub provider_max_output_tokens: u64,
}

impl ModelLimits {
    /// Every capability admitted and no bound drawn: for a codec's own tests.
    pub fn not_stated() -> ModelLimits {
        ModelLimits { streaming: true, tool_calling: true, tool_results: true, image_input: true, audio_input: true, json_response: true, reasoning: true, context_tokens: u64::MAX, max_output_tokens: u64::MAX, prefill: true, reasoning_history: true, provider_max_output_tokens: 0 }
    }
}

/// The form a reply must have (old `oneiron-model/src/llm/call.rs` `ResponseFormat`), read from the request's
/// `schema`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResponseFormat {
    Text,
    JsonObject,
    /// JSON text of the schema.
    JsonSchema { name: String, schema: String },
}

/// The parts and the terminal a whole answer reads as.
pub type Served = (Vec<Part>, Terminal);

/// The forms of the slot port, named by every wire: its request and answer, and its description.
fn slot<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<SlotRequest>(names::SLOT_REQUEST);
    w.form::<SlotAnswer>(names::SLOT_ANSWER);
    w.form::<()>(names::NOTHING);
    w.form::<SlotDescribed>(names::SLOT_DESCRIBED);
}

/// The forms of one wire's own: the frame and the far answer of its provider port, when it offers one (the core's
/// stored form, a version byte before the record: bytes taken as they come), and the cloner's, for the one wire that
/// fills it (the end of a send, told by the core, is `core_pack_api::OutcomeTold`).
fn own<W: core_pack_api::FormWalker>(wire: crate::Wire, w: &mut W) {
    if !crate::requests(wire).shapes.is_empty() {
        w.bytes(wire.name(names::REQUEST_FRAME));
        w.bytes(wire.name(names::FAR_ANSWER));
    }
    if wire.fills_cloner() {
        w.form::<CloneMake>(names::CLONE_MAKE);
        w.form::<CloneMade>(names::CLONE_MADE);
        w.form::<CloneLook>(names::CLONE_LOOK);
        w.form::<CloneSeen>(names::CLONE_SEEN);
        w.form::<CloneDelete>(names::CLONE_DELETE);
        w.form::<CloneDeleted>(names::CLONE_DELETED);
        w.form::<core_pack_api::OutcomeTold>(wire.name("form.outcome_told"));
    }
}

/// Walks every form one wire's declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`).
pub fn walk_wire<W: core_pack_api::FormWalker>(wire: crate::Wire, w: &mut W) {
    slot(w);
    own(wire, w);
}

/// Walks every form any wire's declaration names, once each: the slot port's once, then each wire's own.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    slot(w);
    for wire in crate::Wire::ALL {
        own(wire, w);
    }
}

#[cfg(test)]
mod walked {
    use crate::Wire;
    use core_pack_api::FormNames;

    /// The door reads a verb's arguments as text through the form its declaration names: for each wire, every form
    /// its declaration names is walked, none twice, and nothing is walked that it does not name; the walk of all
    /// the wires walks no form twice.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut each = 0;
        for wire in Wire::ALL {
            let mut walked = FormNames::default();
            crate::wire_forms(wire, &mut walked);
            each += walked.against(&crate::declaration(wire)).unwrap_or_else(|why| panic!("{why}"));
        }
        let mut all = FormNames::default();
        crate::forms(&mut all);
        assert_eq!(all.twice(), Vec::new(), "the walk of every wire walks a form twice");
        let named: std::collections::BTreeSet<_> = crate::declarations().iter().flat_map(core_pack_api::named_by).collect();
        assert_eq!(all.names(), named, "the walk of every wire is the forms the wires' declarations name");
        println!("forms walked: {} over {} wires ({each} wire by wire)", all.0.len(), Wire::ALL.len());
    }
}
