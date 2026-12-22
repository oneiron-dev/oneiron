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
    /// The core's request frame and the far side's answer, on the port `local.source`.
    pub const REQUEST_FRAME: Name = Name::new("local.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("local.form.far_answer");
}

/// A model's file as its pin names it: a plain relative path, its SHA-256 as 64 lowercase hex digits, its length.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PinnedFile {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// Where the files are fetched from: a repository of the hub (the declared source host) at ONE full commit (a hub
/// ref resolves to one commit before a pin is made: `hub_revision`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightsSource {
    /// `org/name`.
    pub repo: String,
    /// A full 40-hex commit.
    pub revision: String,
}

/// A model's licence as its model card declares it: the id (`apache-2.0`) and the pinned file that carries its text.
/// Its class comes from `weights_licence`'s table alone, never from the pin: a pin cannot call its own licence
/// permissive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Licence {
    pub id: String,
    pub file: String,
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
    /// The person's yes that took this want, to the licence id its card showed at the pinned commit; `None` when no
    /// yes was needed. Drop's answer carries it, so its undo is taken only while the card still shows that id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence_yes: Option<LicenceYes>,
    pub state: WeightsState,
    /// The files whose hash this row's last run of the fetch checked, by path, in the pin's order. A run cut by a close
    /// is not resumed from this list: the next run starts through `fetch_begins`, which clears it, and checks every
    /// file again from its first byte before `Present`.
    pub checked: Vec<String>,
}

/// The person's yes to a licence line, given to the id that line showed: the id the model card at the pinned commit
/// declares, or `None` for a line that said the card names none. A want honours it only when the card it reads shows
/// that same id: a yes is given to a shown id, never a bare flag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenceYes {
    pub id: Option<String>,
}

/// `local.weights.want`'s input: the pin, and the person's yes to its licence line when the line must be shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantAsked {
    pub pin: ModelPin,
    pub licence_yes: Option<LicenceYes>,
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

/// Walk every form owned by `pack-local-inference` (leaving `model.form.*` to `pack-model-routing`).
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<()>(names::NOTHING);
    w.form::<ModelPin>(names::PIN);
    w.form::<WantAsked>(names::WANT_ASKED);
    w.form::<WeightsNamed>(names::WEIGHTS_NAMED);
    w.form::<WeightsStatus>(names::WEIGHTS_STATUS);
    w.form::<Vec<u8>>(names::CORE_FRAME);
    w.form::<core_pack_api::RequestFrame>(names::REQUEST_FRAME);
    w.form::<core_pack_api::FarAnswer>(names::FAR_ANSWER);
}
