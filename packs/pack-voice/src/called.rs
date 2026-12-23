//! The verbs of OTHER packs this body calls, by name, and the forms its calls carry in and out. The forms of the hub, of
//! recall, of agent-voices and of `egress-policy` are those packs' own, from the crates of the forms they publish. The
//! post of a turn to `talk` is still this pack's guess of its form ([`TurnPost`]).

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Of `agent-voices`: the voice a reply is spoken in (`agentvoice.voice_for`).
pub use forms_agent_voices::{Clip, VoiceFor, VoiceGiven};
/// Of `egress-policy`: the reply's words judged before they are spoken (`egress.judge`).
pub use forms_egress_policy::{JudgeArgs, Verdict};
/// Of `model-routing`, the hub: its calls and their answers.
pub use forms_model_call::{
    Bind, CallAnswered, CallAsked, CallKind, CooldownWhy, Failure, FailureClass, Finish,
    ImageContent, InputUsage, Locality, Message, OfferAble, OffersAsked, OffersShown, OutputUsage,
    PaidBy, Part, PassedOver, ReasoningKind, Role, ServedBy, SpentKind, ToolSpec, Unable, Usage,
};
/// Of `recall-ranking`: `recall.ask`. This pack reads a reply's `mark` and `text`.
pub use forms_recall_ranking::{AskArgs, Mark, Reply};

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
    // NAMES[code-mode]: not called here: recall runs a program of a plan as whoever asked it, this pack among them.
    pub const CODEMODE_VIEW: Name = Name::new("codemode.view");
    // NAMES[talk]: built against section 2 of its brief; the pack is not built.
    pub const TALK_TURN_POST: Name = Name::new("talk.turn.post");

    /// Every verb of another pack this body calls, and the one a call of its reaches as this pack: the pack's own Grant
    /// names them.
    pub const ALL_CALLED: &[Name] = &[
        MODEL_TRANSCRIBE_UNKEPT,
        MODEL_SPEAK_UNKEPT,
        MODEL_GENERATE_UNKEPT,
        MODEL_OFFERS,
        MODEL_BIND,
        MODEL_ATTEMPT_FREE_UNKEPT,
        VOICE_FOR,
        EGRESS_JUDGE,
        RECALL_ASK,
        CODEMODE_VIEW,
        TALK_TURN_POST,
    ];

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
