//! The verbs of OTHER packs this body calls, by name, and their forms spelt again exactly as each pack's names
//! file gives them: a pack's crate cannot name another pack's crate. Postcard, fields in the order written,
//! variants numbered in the order written. Only what this pack's calls carry in and out.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The names of the verbs called, and the words of theirs this body reads.
pub mod names {
    use core_pack_api::base::register::Name;
    // NAMES[model-routing]: the three kinds of call, and the verbs its walk calls inside them (its part 2).
    /// Every call of the hub is asked off the record: the Gate keeps no answer of these verbs, so the words heard,
    /// the sound said and the reply's words stand in no kept answer.
    pub const MODEL_TRANSCRIBE_UNKEPT: Name = Name::new("model.transcribe.unkept");
    pub const MODEL_SPEAK_UNKEPT: Name = Name::new("model.speak.unkept");
    pub const MODEL_GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    /// The offers a call bound this way would be tried at, in the walk's order (a read): asked before a reply
    /// that is to be spoken in a voice of one provider.
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    pub const MODEL_BIND: Name = Name::new("model.bind");
    /// The hub's kind of row for the fill turn of a place: a caller of a kind of call that can be held first names
    /// that row (the hub's names page, part 0a). The key's bytes are the postcard encoding of the place.
    pub const MODEL_FILL: Name = Name::new("model.fill");
    /// The kinds of call of the hub this body makes: each names the fill turn of the act's place.
    pub const HUB_CALLS: &[Name] = &[MODEL_TRANSCRIBE_UNKEPT, MODEL_SPEAK_UNKEPT, MODEL_GENERATE_UNKEPT];
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    // NAMES[agent-voices]
    pub const VOICE_FOR: Name = Name::new("agentvoice.voice_for");
    // NAMES[egress-policy]
    pub const EGRESS_JUDGE: Name = Name::new("egress.judge");
    // NAMES[recall-ranking]
    pub const RECALL_ASK: Name = Name::new("recall.ask");
    /// The effort of a call: light, under the call deadline.
    pub const RECALL_EFFORT_CALL: &str = "call";
    /// The form the rows are asked in: plain text for the reply's model.
    pub const RECALL_FORM_TEXT: &str = "txt";
    // NAMES[talk]: built against section 2 of its brief; the pack is not built.
    pub const TALK_TURN_POST: Name = Name::new("talk.turn.post");

    /// Every verb of another pack this body calls: the pack's own Grant names them.
    pub const ALL_CALLED: &[Name] = &[MODEL_TRANSCRIBE_UNKEPT, MODEL_SPEAK_UNKEPT, MODEL_GENERATE_UNKEPT, MODEL_OFFERS, MODEL_BIND, MODEL_ATTEMPT_FREE_UNKEPT, VOICE_FOR, EGRESS_JUDGE, RECALL_ASK, TALK_TURN_POST];

    /// The role each kind of call binds by (the hub's part 6: what the old code bound them by).
    pub const ROLE_HEAR: &str = "asr";
    pub const ROLE_SPEAK: &str = "tts_deferred";
    /// The purpose a reply binds by: an entry of the hub's `model.purposes`.
    pub const PURPOSE_REPLY: &str = "voice";
}

/// The media type of the sound handed to and taken from a speech call.
pub const WAV: &str = "audio/wav";

// NAMES[model-routing]: `model.form.call_asked`.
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

impl CallAsked {
    /// A call with these messages, bound by `bind`, that somebody waits on.
    pub fn of(bind: Bind, messages: Vec<Message>) -> CallAsked {
        CallAsked { bind, messages, tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: None, nobody_waits: false, voice: None }
    }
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

impl Message {
    pub fn text(role: Role, text: &str) -> Message {
        Message { role, parts: vec![Part::Text { text: text.to_string(), signature: None }] }
    }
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
    /// `data` is standard base64 of the bytes.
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

// NAMES[model-routing]: `model.form.offers_asked`, the input of `model.offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersAsked {
    pub bind: Bind,
    pub kind: CallKind,
}

/// The hub's kinds of call, in its order.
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

// NAMES[model-routing]: `model.form.offers_shown`: the offers that can serve, in the order a walk tries them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShown {
    pub role: String,
    pub able: Vec<OfferAble>,
    pub unable: Vec<PassedOver>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAble {
    pub offer: String,
    pub model: String,
    /// The provider's name in the hub's catalogue.
    pub provider: String,
    pub locality: Locality,
    pub paid: PaidBy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaidBy {
    Use,
    Plan,
    Free,
}

// NAMES[model-routing]: `model.form.call_answered`, less the host the call ran at, which stands after these fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAnswered {
    pub parts: Vec<Part>,
    pub finish: Finish,
    pub usage: Option<Usage>,
    pub served: ServedBy,
    pub partial: Option<Failure>,
}

impl CallAnswered {
    /// The text parts of the answer, in order.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|p| if let Part::Text { text, .. } = p { Some(text.as_str()) } else { None })
    }
    /// The first audio part of the answer, as it stands (base64).
    pub fn first_audio(&self) -> Option<&str> {
        self.parts.iter().find_map(|p| if let Part::Audio { data, .. } = p { Some(data.as_str()) } else { None })
    }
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
    pub input: InputUsage,
    pub output: OutputUsage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputUsage {
    pub total: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputUsage {
    pub total: u64,
    pub text: u64,
    pub reasoning: u64,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locality {
    OnDevice,
    OwnServer,
    ThirdParty,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedOver {
    pub offer: String,
    pub why: Unable,
}

/// All eleven variants, in the hub's order: an answer may hold any of them.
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
    PaidNotCarried,
    AnswerKept,
    OutsideAgent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CooldownWhy {
    RateWindow,
    SpentWindow,
    SpentCredit,
    Unhealthy,
    Cleared,
    Recovered,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub class: FailureClass,
    pub retry_after_secs: Option<u64>,
    pub resets_at: Vec<u64>,
    pub spent: Option<SpentKind>,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpentKind {
    Window,
    Credit,
}

// NAMES[agent-voices]: `agentvoice.form.voice_for`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceFor {
    pub voice: String,
    pub provider: Name,
    pub clip_each_call: bool,
    pub register: Option<String>,
    pub include_generated: bool,
}

// NAMES[agent-voices]: `agentvoice.form.voice_given`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceGiven {
    Target { provider_voice_id: String },
    Clips { voice: String, register: String, clips: Vec<Clip> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub media_type: String,
    pub audio: Vec<u8>,
    pub words: String,
}

// NAMES[egress-policy]: `egress.form.judge_args`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    pub text: String,
    pub about: Option<RowKey>,
}

// NAMES[egress-policy]: `egress.form.verdict`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub word: Name,
    pub rule: Option<String>,
    pub deliver: bool,
    pub matched: Vec<String>,
    pub not_judged: Vec<String>,
    pub help: Option<RowKey>,
}

// NAMES[talk]: the input of `talk.turn.post`, built against section 2 of its brief (the head the writer read, the
// message answered, the parts, `once_for`, `continues` or `regenerates`, an end mark). The pack is not built: this
// form is a guess of its fields' order and is looked at again when its names file stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPost {
    pub thread: Option<Id>,
    pub head_read: Option<Id>,
    pub answers: Option<Id>,
    pub parts: Vec<String>,
    pub once_for: Option<Id>,
    pub continues: Option<Id>,
    pub regenerates: Option<Id>,
    pub end: TurnEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnEnd {
    Complete,
    Incomplete,
}

// NAMES[talk]: what `talk.turn.post` answers, as far as this pack reads it: the turn's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPosted {
    pub turn: Id,
}

// NAMES[recall-ranking]: `recall.form.ask_args`, its twelve fields in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AskArgs {
    pub question: String,
    pub vector: Option<Vec<f32>>,
    pub vector_space: Option<Id>,
    pub kinds: Vec<Name>,
    pub seeds: Vec<RowKey>,
    pub window: Option<TimeWindow>,
    pub effort: Option<String>,
    pub rows: Option<u32>,
    pub reader: Option<String>,
    pub reader_tokens: Option<u64>,
    pub deadline_ms: Option<u64>,
    pub form: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeWindow {
    pub from_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub clock: Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clock {
    Occurred,
    Learned,
    Either,
    Both,
}

// NAMES[recall-ranking]: `recall.form.reply`, its eleven fields in order. This pack reads `mark` and `text`; the
// rest is spelt so that the bytes read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub mark: Mark,
    pub why: Vec<Why>,
    pub effort: String,
    pub rows: Vec<Served>,
    pub cut: Vec<RecallCut>,
    pub withheld_by_floor: u32,
    pub empty: Option<Empty>,
    pub reads: Vec<ReadMade>,
    pub run: Option<Id>,
    pub text: Option<String>,
    pub handle: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    Full,
    Degraded,
    Partial,
    Abstained,
    Skipped,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    SkippedByProfile,
    Deadline { deadline_ms: u64 },
    ReadNotMade { read: Read, need: String },
    StageNotStarted { stage: ModelStage, why: String },
    NoEvidence,
    ReadCeiling { read: Read, at_most: u32 },
    RowsCeiling { at_most: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Read {
    Words,
    Vector,
    Sounds,
    Time,
    Walk,
    Sources,
    Ladder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStage {
    SecondQuestion,
    Rerank,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Served {
    pub key: RowKey,
    pub version: Id,
    pub kind: Name,
    pub place: Place,
    pub sources: Vec<RowKey>,
    pub sources_not_shown: u32,
    pub score: f32,
    pub parts: Vec<ScorePart>,
    pub text: String,
    pub occurred: Option<Moment>,
    pub learned: Moment,
}

/// The names file's `Part` of a served row (named apart from the hub's `Part` here).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScorePart {
    pub signal: Signal,
    pub value: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    Words,
    Vector,
    Fused,
    Recency,
    Matched,
    Walk,
}

/// The names file's `Cut` (named apart from a cut of a reply here).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecallCut {
    pub key: RowKey,
    pub why: CutWhy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutWhy {
    Rows,
    ReaderBudget,
    Replaced,
    Withdrawn,
    NotApproved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {
    pub reason: String,
    pub hint: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadMade {
    pub read: Read,
    pub hits: u32,
}
