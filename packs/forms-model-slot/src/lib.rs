//! The forms of the port `model.slot`, which a filler that speaks to a model reads and answers beside those of `forms-
//! model-call`: the request on its route, what the filler serves, an answer in parts, a continuation. Every other
//! crate that sends or reads one names this crate: `pack-model-routing` is the publisher, and no other crate spells a
//! type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use forms_model_call::{
    CallKind, Failure, ImageContent, Message, ReasoningKind, Terminal, ToolSpec,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The kept login a filler names in its request frame: ids only, never a value. The broker places the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginHandle {
    pub login: Id,
    pub account: Id,
}

/// Where and how the filler speaks to the model: copied from the `model.provider` row of the offer, because a
/// filler is shown no row of this pack.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The raw spellings of a typed control that this model's abilities admit (`raw_controls_admitted`): a filler
    /// forwards no other raw spelling of a tool or of a JSON reply, from `params` or from `provider_options`.
    pub raw_controls: Vec<String>,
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotDescribed {
    pub models: Vec<ModelHere>,
    /// The filler says of its own entry for `serve` that the Gate keeps no answer of it: the entry is a read, or a
    /// write declared with its answer not kept. Only such a filler is asked by the verbs off the record.
    pub serve_keeps_no_answer: bool,
}

/// One event of an answer that comes in parts (old `LlmStreamEvent`). `part_id` names one part across its start,
/// its deltas and its end. A filler gives the whole answer as `SlotAnswer` today; these are the form of an answer
/// in parts when the core carries one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StreamEvent {
    TextStart {
        part_id: String,
    },
    TextDelta {
        part_id: String,
        text: String,
    },
    TextEnd {
        part_id: String,
        signature: Option<String>,
    },
    ReasoningStart {
        part_id: String,
        signature: Option<String>,
        kind: ReasoningKind,
        data: Option<String>,
    },
    ReasoningDelta {
        part_id: String,
        text: String,
    },
    ReasoningEnd {
        part_id: String,
        signature: Option<String>,
    },
    ToolCallStart {
        part_id: String,
        call_id: String,
        name: String,
    },
    ToolCallDelta {
        part_id: String,
        input_fragment: String,
    },
    /// `input` is JSON text.
    ToolCallEnd {
        part_id: String,
        call_id: String,
        name: String,
        input: String,
        signature: Option<String>,
    },
    ToolResultStart {
        part_id: String,
        call_id: String,
    },
    ToolResultDelta {
        part_id: String,
        output_fragment: String,
    },
    /// `output` is JSON text.
    ToolResultEnd {
        part_id: String,
        call_id: String,
        output: String,
        is_error: bool,
    },
    ImageStart {
        part_id: String,
        media_type: String,
    },
    ImageDelta {
        part_id: String,
        data_fragment: String,
    },
    ImageEnd {
        part_id: String,
        media_type: String,
        image: ImageContent,
    },
    /// The one terminal: the whole message again, and the usage.
    Done {
        message: Message,
        terminal: Terminal,
    },
    /// The one failure, in place of `Done`.
    Failed(Failure),
}

/// What an attempt hands the filler at `model.slot`'s `serve`: the [`SlotRequest`], then the name of the route the
/// request leaves by (`route_name_of` its offer), so the core can bind the route it judges. Its bytes are the
/// `SlotRequest`'s with the name after them: a filler that reads a `SlotRequest` alone reads the same request. The
/// name is the catalogue's, never a row's key or a word of the person. NAMES[model-wire]: read this form to hear the
/// route.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotRequestOnRoute {
    pub request: SlotRequest,
    pub route_name: String,
}
