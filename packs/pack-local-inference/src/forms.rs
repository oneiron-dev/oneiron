//! The forms of the pack: the pin of a model's weights (its recipe), the row of `local.weights`, the verbs' inputs
//! and outputs, and the forms of the port `model.slot` as this filler reads and answers them.

use serde::{Deserialize, Serialize};

/// The names of the forms.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("local.form.nothing");
    pub const PIN: Name = Name::new("local.form.pin");
    pub const WANT_ASKED: Name = Name::new("local.form.want_asked");
    pub const WEIGHTS_NAMED: Name = Name::new("local.form.weights_named");
    pub const WEIGHTS_STATUS: Name = Name::new("local.form.weights_status");
    pub const CORE_FRAME: Name = Name::new("local.form.core_frame");
}

/// A model's file as its pin names it: a plain relative path, its SHA-256 as 64 lowercase hex digits, its length.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PinnedFile {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// Where the files are fetched from: a hub repository at ONE full commit (a hub ref resolves to one commit).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsSource {
    /// The model's source host, e.g. `huggingface.co`: the one outside request is a GET there.
    pub host: String,
    /// `owner/name`.
    pub repo: String,
    /// A full 40-hex commit.
    pub revision: String,
}

/// What the licence says of use for money: the person reads the line; the pack decides nothing from it but whether
/// the line is shown before the want (ruling (b)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommercialUse {
    Allowed,
    NonCommercial,
    Unknown,
}

/// A model's licence: its name (`apache-2.0`), the one plain line shown to the person, and its commercial use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Licence {
    pub name: String,
    pub line: String,
    pub commercial_use: CommercialUse,
}

/// THE RECIPE: the pin of a model's weights. `model` is the `model.model` id of `model-routing`'s catalogue and the
/// `wire_model` of an offer this pack serves; every file is pinned by hash and length.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPin {
    pub model: String,
    pub source: WeightsSource,
    pub files: Vec<PinnedFile>,
    pub licence: Licence,
}

/// The state of one pin on one machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeightsState {
    /// Wanted; the fetch job is armed for it.
    Wanted,
    /// Every file present and its hash checked.
    Present,
    /// Failed, with the word and the file it failed at (a path of the pin, never content).
    Failed { word: String, file: Option<String> },
}

/// A row of `local.weights`: one pin on one machine. Its key is `pin_digest` (the core's fingerprint of the pin's
/// stored form, a model's digest and no secret); it stays on the machine that wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsRow {
    pub pin: ModelPin,
    pub pin_digest: String,
    /// The licence line was shown to the person who wanted it.
    pub licence_shown: bool,
    pub state: WeightsState,
    /// The files whose hash was checked, by path: a fetch cut by a close starts again from the first byte of the first
    /// file not in this list (and checks every hash again before `Present`).
    pub checked: Vec<String>,
}

/// `local.weights.want`'s input: the pin, and the person's yes to its licence line when the line must be shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantAsked {
    pub pin: ModelPin,
    pub licence_yes: bool,
}

/// The answer of the writes: the row's key and its state. Never content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsNamed {
    pub pin_digest: String,
    pub state: WeightsState,
}

/// `local.status`'s answer: every row of this machine, in key order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsStatus {
    pub rows: Vec<WeightsNamed>,
}

/// The forms of the port `model.slot`, copied from `model-routing`'s published names (part 1); a test compares the
/// bytes with that pack's own forms. NAMES[model-routing].
pub mod slot {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::scope::Moment;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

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

    /// A route is an OFFER with its host: `host` None is a model on this machine, the only route this pack serves.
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

    /// What a walk hands the filler: the request, then the route's name (`model.route.<offer>`).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SlotRequestOnRoute {
        pub request: SlotRequest,
        pub route_name: String,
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
        pub model_answered: Option<String>,
        pub partial: Option<Failure>,
    }

    /// The closed list, in its postcard order.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
        /// A code or a stage, at most 200 bytes; never a part of the request or of the answer.
        pub detail: String,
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
}
