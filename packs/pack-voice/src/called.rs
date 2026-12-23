//! The verbs of OTHER packs this body calls, by name, and the forms its calls carry in and out. The hub's and
//! `egress-policy`'s are those packs' own, from their crates of published forms. The other packs' have no crate yet:
//! they are spelt again exactly as each pack's names file gives them (a pack's crate cannot name another pack's crate;
//! postcard, fields in the order written, variants numbered in the order written).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use forms_egress_policy::{JudgeArgs, Verdict};
pub use forms_model_call::{
    Bind, CallAnswered, CallAsked, CallKind, CooldownWhy, Failure, FailureClass, Finish,
    ImageContent, InputUsage, Locality, Message, OfferAble, OffersAsked, OffersShown, OutputUsage,
    PaidBy, Part, PassedOver, ReasoningKind, Role, ServedBy, SpentKind, ToolSpec, Unable, Usage,
};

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

/// A call of the hub with these messages, bound by `bind`, that somebody waits on.
pub fn call_of(bind: Bind, messages: Vec<Message>) -> CallAsked {
    CallAsked {
        bind,
        messages,
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

/// A message of one text part.
pub fn text_message(role: Role, text: &str) -> Message {
    Message {
        role,
        parts: vec![Part::Text {
            text: text.to_string(),
            signature: None,
        }],
    }
}

/// The text parts of an answer of the hub, in order.
pub fn texts(answered: &CallAnswered) -> impl Iterator<Item = &str> {
    answered.parts.iter().filter_map(|p| {
        if let Part::Text { text, .. } = p {
            Some(text.as_str())
        } else {
            None
        }
    })
}

/// The first audio part of an answer of the hub, as it stands (base64).
pub fn first_audio(answered: &CallAnswered) -> Option<&str> {
    answered.parts.iter().find_map(|p| {
        if let Part::Audio { data, .. } = p {
            Some(data.as_str())
        } else {
            None
        }
    })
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

// NAMES[recall-ranking]: `recall.form.ask_args`, its twelve fields in order. Its tail, a spread of the rows over time and
// a plan, is not asked for here: an ask without it ends at these.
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
// rest is spelt so that the bytes read. A reply may say more after them, its tail: [`ServedAs`], then [`PlanRan`].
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

/// The tail of a reply some of whose texts are passages of longer rows. This pack opens no whole row: it reads past it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedAs {
    pub texts: Vec<ServedText>,
    pub spread_stretches: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServedText {
    Whole,
    Passage { whole: String },
}

/// The end of the tail of a reply made by a plan that was handed in, and not by its effort's own. This pack reads past it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRan {
    pub name: String,
    pub version: Option<PlanVersion>,
    pub legs: Vec<LegMade>,
    pub not_run: Vec<NotRun>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanVersion {
    pub plan: Id,
    pub version: u32,
    pub row: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegMade {
    pub round: u32,
    pub leg: String,
    pub hits: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRun {
    pub round: u32,
    pub step: String,
    pub word: Name,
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
