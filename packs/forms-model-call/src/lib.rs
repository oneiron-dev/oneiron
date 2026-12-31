//! The forms of a call of a model, as `model-routing` publishes them: the parts of a message, a call and its answer,
//! the offers that can serve it, an attempt and its answer, and the two rows of the catalogue that another pack may put,
//! a model's and its offer's. Every other crate that sends or reads one names this crate: `pack-model-routing` is the
//! publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    Base64 {
        data: String,
    },
    Url {
        url: String,
    },
}

/// One part of a message: the same shape in a request and in an answer, in order (old `ContentPart`). The last two
/// are the answers of the kinds of call that give numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Part {
    Text {
        text: String,
        signature: Option<String>,
    },
    Reasoning {
        text: String,
        signature: Option<String>,
        kind: ReasoningKind,
        data: Option<String>,
    },
    /// `input` is JSON text.
    ToolCall {
        call_id: String,
        name: String,
        input: String,
        signature: Option<String>,
    },
    /// `output` is JSON text.
    ToolResult {
        call_id: String,
        output: String,
        is_error: bool,
    },
    Image {
        media_type: String,
        image: ImageContent,
    },
    /// `data` is standard base64 of the bytes.
    Audio { media_type: String, data: String },
    /// One embedding.
    Vector { values: Vec<f32> },
    /// The score of the document or candidate at `index` (counted from 0 among the messages after the first).
    Score { index: u32, score: f32 },
    /// In an `Image` call: the mask of the reference image before it (the area to change). Never in an answer.
    ImageMask {
        media_type: String,
        image: ImageContent,
    },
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

/// Why the model stopped (old `FinishReason`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Finish {
    Stop,
    Length,
    ToolCalls,
    ContentFiltered,
    Cancelled,
    /// A reason of the provider's own, by its name.
    Other {
        name: String,
    },
    /// The stream ended with two terminals that disagree.
    Incomplete,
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

/// The closed list of failure classes a filler answers. The walk holds the one rule for each (`pack-model-routing`'s
/// `forms::after`).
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
    /// The reset moments the provider named, in seconds since 1970, at most `bounds::RESETS`.
    pub resets_at: Vec<u64>,
    /// Set when the class is `QuotaSpent`.
    pub spent: Option<SpentKind>,
    /// The provider's code or stage for the failure (`overloaded_error`, `connect`): a word, never a part of the
    /// request or of an answer. At most `bounds::NAME_BYTES`.
    pub detail: String,
}

/// The answer of `model.slot.serve`: the ordered parts and then one terminal with the usage, or one failure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SlotAnswer {
    Served {
        parts: Vec<Part>,
        terminal: Terminal,
    },
    Failed(Failure),
}

/// What a caller names to be bound to offers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Bind {
    /// A role of `model.roles` (`chat`, `compaction`).
    Role(String),
    /// A purpose of `model.purposes` (`extraction`), which names its role.
    Purpose(String),
    /// A role narrowed to the models its caller names, in the caller's order (the models a run's resolved context
    /// asks for): the role's own offers of those models and no other, each judged as every bound offer is. An empty
    /// list admits NONE: a caller with no list of its own names the role alone.
    Scoped { role: String, models: Vec<String> },
    /// Per-call on-device restriction (G109): the routing pack enforces on-device-only routing at `model.bind` and at
    /// every attempt, passing over every non-`Locality::OnDevice` offer as `Unable::Failed(FailureClass::RouteRefused)`.
    OnDevice(Box<Bind>),
}

impl Bind {
    /// Restricts this bind to on-device offers only; returns `self` unchanged if already `Bind::OnDevice`.
    pub fn on_device(self) -> Bind {
        match self {
            already @ Bind::OnDevice(_) => already,
            other => Bind::OnDevice(Box::new(other)),
        }
    }

    /// Whether this bind carries the per-call on-device restriction.
    pub fn is_on_device(&self) -> bool {
        matches!(self, Bind::OnDevice(_))
    }

    /// Peels at most one `Bind::OnDevice` wrapper, returning `Some((inner, true))` for a single `Bind::OnDevice`
    /// wrapping a non-`OnDevice` bind, `Some((self, false))` for `Role`/`Purpose`/`Scoped`, and `None` for nested
    /// `Bind::OnDevice(Box::new(Bind::OnDevice(_)))`.
    pub fn peel_on_device(&self) -> Option<(&Bind, bool)> {
        match self {
            Bind::OnDevice(inner) => match inner.as_ref() {
                Bind::OnDevice(_) => None,
                base => Some((base, true)),
            },
            base => Some((base, false)),
        }
    }
}

mod bind_de {
    use super::Bind;
    use serde::de::{
        self, Deserialize, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess,
        VariantAccess, Visitor,
    };
    use std::fmt;
    use std::marker::PhantomData;

    const BIND_VARIANTS: &[&str] = &["Role", "Purpose", "Scoped", "OnDevice"];
    const SCOPED_FIELDS: &[&str] = &["role", "models"];
    const ON_DEVICE_DEPTH_ERR: &str = "nested Bind::OnDevice exceeds maximum depth";

    enum BindVariant {
        Role,
        Purpose,
        Scoped,
        OnDevice,
    }

    struct BindVariantVisitor;

    impl Visitor<'_> for BindVariantVisitor {
        type Value = BindVariant;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("variant identifier")
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                0 => Ok(BindVariant::Role),
                1 => Ok(BindVariant::Purpose),
                2 => Ok(BindVariant::Scoped),
                3 => Ok(BindVariant::OnDevice),
                _ => Err(de::Error::invalid_value(
                    de::Unexpected::Unsigned(value),
                    &"variant index 0 <= i < 4",
                )),
            }
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                "Role" => Ok(BindVariant::Role),
                "Purpose" => Ok(BindVariant::Purpose),
                "Scoped" => Ok(BindVariant::Scoped),
                "OnDevice" => Ok(BindVariant::OnDevice),
                _ => Err(de::Error::unknown_variant(value, BIND_VARIANTS)),
            }
        }

        fn visit_bytes<E>(self, value: &[u8]) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                b"Role" => Ok(BindVariant::Role),
                b"Purpose" => Ok(BindVariant::Purpose),
                b"Scoped" => Ok(BindVariant::Scoped),
                b"OnDevice" => Ok(BindVariant::OnDevice),
                _ => {
                    let value = String::from_utf8_lossy(value);
                    Err(de::Error::unknown_variant(&value, BIND_VARIANTS))
                }
            }
        }
    }

    impl<'de> Deserialize<'de> for BindVariant {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_identifier(BindVariantVisitor)
        }
    }

    enum ScopedField {
        Role,
        Models,
        Ignore,
    }

    struct ScopedFieldVisitor;

    impl Visitor<'_> for ScopedFieldVisitor {
        type Value = ScopedField;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("field identifier")
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                0 => Ok(ScopedField::Role),
                1 => Ok(ScopedField::Models),
                _ => Ok(ScopedField::Ignore),
            }
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                "role" => Ok(ScopedField::Role),
                "models" => Ok(ScopedField::Models),
                _ => Ok(ScopedField::Ignore),
            }
        }

        fn visit_bytes<E>(self, value: &[u8]) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                b"role" => Ok(ScopedField::Role),
                b"models" => Ok(ScopedField::Models),
                _ => Ok(ScopedField::Ignore),
            }
        }
    }

    impl<'de> Deserialize<'de> for ScopedField {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_identifier(ScopedFieldVisitor)
        }
    }

    struct ScopedVisitor;

    impl<'de> Visitor<'de> for ScopedVisitor {
        type Value = Bind;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("struct variant Bind::Scoped")
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let role = seq.next_element()?.ok_or_else(|| {
                de::Error::invalid_length(0, &"struct variant Bind::Scoped with 2 elements")
            })?;
            let models = seq.next_element()?.ok_or_else(|| {
                de::Error::invalid_length(1, &"struct variant Bind::Scoped with 2 elements")
            })?;
            Ok(Bind::Scoped { role, models })
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut role: Option<String> = None;
            let mut models: Option<Vec<String>> = None;
            while let Some(key) = map.next_key::<ScopedField>()? {
                match key {
                    ScopedField::Role => {
                        if role.is_some() {
                            return Err(de::Error::duplicate_field("role"));
                        }
                        role = Some(map.next_value()?);
                    }
                    ScopedField::Models => {
                        if models.is_some() {
                            return Err(de::Error::duplicate_field("models"));
                        }
                        models = Some(map.next_value()?);
                    }
                    ScopedField::Ignore => {
                        let _ = map.next_value::<de::IgnoredAny>()?;
                    }
                }
            }
            let role = role.ok_or_else(|| de::Error::missing_field("role"))?;
            let models = models.ok_or_else(|| de::Error::missing_field("models"))?;
            Ok(Bind::Scoped { role, models })
        }
    }

    /// Type-level remaining `Bind::OnDevice` depth budget: statically non-recursive (at most 3
    /// frames: `Depth2 -> Depth1 -> Depth0`), rejecting a third nested `OnDevice` without
    /// recursing.
    trait OnDeviceDepth<'de> {
        fn decode_on_device<V>(access: V) -> Result<Bind, V::Error>
        where
            V: VariantAccess<'de>;
    }

    struct Depth0;
    struct Depth1;
    struct Depth2;

    impl<'de> OnDeviceDepth<'de> for Depth0 {
        fn decode_on_device<V>(_access: V) -> Result<Bind, V::Error>
        where
            V: VariantAccess<'de>,
        {
            Err(de::Error::custom(ON_DEVICE_DEPTH_ERR))
        }
    }

    impl<'de> OnDeviceDepth<'de> for Depth1 {
        fn decode_on_device<V>(access: V) -> Result<Bind, V::Error>
        where
            V: VariantAccess<'de>,
        {
            let inner = access.newtype_variant_seed(BindLayer::<Depth0>(PhantomData))?;
            Ok(Bind::OnDevice(Box::new(inner)))
        }
    }

    impl<'de> OnDeviceDepth<'de> for Depth2 {
        fn decode_on_device<V>(access: V) -> Result<Bind, V::Error>
        where
            V: VariantAccess<'de>,
        {
            let inner = access.newtype_variant_seed(BindLayer::<Depth1>(PhantomData))?;
            Ok(Bind::OnDevice(Box::new(inner)))
        }
    }

    struct BindLayer<L>(PhantomData<L>);

    impl<'de, L: OnDeviceDepth<'de>> Visitor<'de> for BindLayer<L> {
        type Value = Bind;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("enum Bind")
        }

        fn visit_enum<A>(self, data: A) -> Result<Self::Value, A::Error>
        where
            A: EnumAccess<'de>,
        {
            let (variant, access) = data.variant::<BindVariant>()?;
            match variant {
                BindVariant::Role => access.newtype_variant::<String>().map(Bind::Role),
                BindVariant::Purpose => access.newtype_variant::<String>().map(Bind::Purpose),
                BindVariant::Scoped => access.struct_variant(SCOPED_FIELDS, ScopedVisitor),
                BindVariant::OnDevice => L::decode_on_device(access),
            }
        }
    }

    impl<'de, L: OnDeviceDepth<'de>> DeserializeSeed<'de> for BindLayer<L> {
        type Value = Bind;

        fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_enum("Bind", BIND_VARIANTS, self)
        }
    }

    impl<'de> Deserialize<'de> for Bind {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            BindLayer::<Depth2>(PhantomData).deserialize(deserializer)
        }
    }
}

/// The input of every kind of call (`model.generate` and the rest).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallAsked {
    pub bind: Bind,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    /// As `SlotRequest::params`.
    pub params: BTreeMap<String, String>,
    /// The JSON schema the reply must fit, as JSON text. A reply that does not fit is asked again, at most
    /// `model.schema.attempts` times, and only at an offer that is not a third party's.
    pub schema: Option<String>,
    /// The caller's one deadline for the call.
    pub deadline: Option<Moment>,
    /// Nobody waits on this work. No rule reads it while the paid path is closed: what happens when the payer's line
    /// does not hold the quote is a key's to say, and that key returns with the paid path.
    pub nobody_waits: bool,
    /// In a `Speak` call, `<provider>/<voice>` restricts the walk to the provider before the first `/`.
    /// The filler gets `<voice>` in `SlotRequest::voice`; an unknown prefix never falls back to another provider.
    /// Without a `/`, the walk passes the voice unchanged only to the provider of the first bound offer.
    /// If that provider is unknown or differs from the first able offer's provider, nothing is sent.
    /// `None` uses the provider's default voice without restricting the walk to one provider.
    pub voice: Option<String>,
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
    /// What the attempt cost in `UNIT_MICRO_USD`: the reported usage at the offer's prices, or the quote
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
    /// kept on this machine and its provider names a host (`LOCAL_ONLY`).
    Failed(FailureClass),
    /// It is paid by use, and a paid request cannot be sent and answered inside its act yet (`model.paid_not_carried`).
    PaidNotCarried,
    /// The call is off the record and this offer's filler has not said that its entry keeps no answer
    /// (`model.answer_kept`): it is not asked.
    AnswerKept,
    /// Its row is marked as an outside agent (`OfferRow::outside_agent`): a walk hands it no call and takes no answer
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
    /// `route_name_of` the offer.
    pub route_name: String,
    /// The host its requests go to, from its provider's row; None: a model on this machine.
    pub host: Option<String>,
}

/// The answer of `model.offers` as far as its routes: what it showed before 0.3.0, then the route of each able offer in
/// the same order. Its bytes are the [`OffersShown`]'s with the routes after them: a reader of `OffersShown` alone reads
/// the same. The whole answer is [`OffersWithContexts`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffersShownOnRoutes {
    pub offers: OffersShown,
    pub routes: Vec<OfferRoute>,
}

/// The answer of `model.offers`: the offers on their routes, then the context room of each able offer's model, in tokens
/// and in the same order. One figure for each able offer, also where two offers name one model, and none for an offer
/// passed over. A figure is `Model::context_tokens` of the model's row in force for this act, the number an attempt at
/// that offer hands its filler (`ModelLimits::context_tokens`): 0 where the row states none, and no other number is put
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

/// The first field of a [`Bound`], for who asks only when a bind was made: it reads an answer the Gate kept from before
/// a later field as it reads one of today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundHead {
    pub at: Moment,
}

/// The first published form of [`Bound`], which ends at `offers`. An answer that names no first provider ends here, and
/// so does one the Gate kept from before that field: neither reads as a whole [`Bound`]. A caller that needs the offers
/// and not the provider reads this form with `postcard::take_from_bytes`, which leaves the rest unread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundFirst {
    pub at: Moment,
    pub offers: OffersShown,
}

/// How an offer is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PaidBy {
    /// Money leaves with each call: only `model.attempt.paid` may try it.
    Use,
    /// A plan with usage windows: a spent window is a cooldown and leads to no charge.
    Plan,
    Free,
}

/// The price of each unit of a model, in `UNIT_MICRO_USD` for a million tokens.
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
    /// What it can do beside the kinds of call: a filler is handed them as `ModelLimits`.
    pub abilities: Vec<ModelAbility>,
}

/// One thing a model can do, as its row says (the old capabilities of a catalogue entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ModelAbility {
    Streaming,
    ToolCalling,
    ToolResults,
    JsonResponse,
    Reasoning,
    /// It continues a trailing assistant message as its own answer (old `LlmCapability::AssistantPrefill`).
    Prefill,
    /// It reads an assistant message's reasoning back as a field of its own, apart from the content (old
    /// `LlmCapability::ReasoningContentHistory`): how history is sent, never a request to reason.
    ReasoningHistory,
}

/// An offer, keyed by `name` and the place that wrote it: the six fields other packs write in full. A row of
/// `model.offer` is an `OfferRow`, whose bytes are these when the offer is not marked.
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

/// The input of `model.heal.report`: one reply of a model that a caller's loop healed. Counts alone: the report
/// has no field for a word of the reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealReport {
    /// The id of a `model.model` row in force for the caller.
    pub model: String,
    /// How many repairs this one reply took: at least 1.
    pub repairs: u32,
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
    /// An Owner put the offer back at `until`: no rest, and every rest of the offer written at this row's place or
    /// inside it up to that moment counts no more. A row of its own key beside the place's rest row: it is put,
    /// never deleted, so it travels.
    Cleared,
    /// The offer was stable again at `until` after a health rest: every health rest of the offer written at this
    /// row's place, above it or inside it up to that moment counts no more. A row of its own key, put and never
    /// deleted: another machine reads the same recovery from the same rows.
    Recovered,
}

impl Finish {
    /// A provider's own reason, by its name (old `provider_finish_reason`): a name that begins with `fallback:` or
    /// `authored:` is the engine's own to write, so a provider's is marked as the provider's.
    pub fn of_provider(name: &str) -> Finish {
        let reserved = name.starts_with("fallback:") || name.starts_with("authored:");
        Finish::Other {
            name: if reserved {
                format!("provider:{name}")
            } else {
                name.to_string()
            },
        }
    }
}

impl FailureClass {
    pub const ALL: [FailureClass; 14] = {
        use FailureClass::*;
        [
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
        ]
    };

    /// The class as the word `model-routing` declares for it: `model.failure.<class>`.
    pub fn word(self) -> Name {
        use FailureClass::*;
        Name::new(match self {
            RateLimited => "model.failure.rate_limited",
            QuotaSpent => "model.failure.quota_spent",
            ServerError => "model.failure.server_error",
            Timeout => "model.failure.timeout",
            NotSent => "model.failure.not_sent",
            RouteRefused => "model.failure.route_refused",
            Auth => "model.failure.auth",
            SeatSignedOut => "model.failure.seat_signed_out",
            Empty => "model.failure.empty",
            InvalidRequest => "model.failure.invalid_request",
            ContextExceeded => "model.failure.context_exceeded",
            ContentFiltered => "model.failure.content_filtered",
            Unsupported => "model.failure.unsupported",
            CutAfterSend => "model.failure.cut_after_send",
        })
    }
}

impl Failure {
    /// A failure of a class with no further fact.
    pub fn of(class: FailureClass) -> Failure {
        Failure {
            class,
            retry_after_secs: None,
            resets_at: Vec::new(),
            spent: None,
            detail: String::new(),
        }
    }
}

impl CallAnswered {
    /// The text parts of the answer, in order, joined; reasoning and every other part are not the summary's words.
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| {
                if let Part::Text { text, .. } = p {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// The pack name of the chat wire whose risky Vault Setting (`wire_chat.servers`) attests
/// Owner-declared literal loopback endpoints explicitly marked `"on_device": true` (G109).
pub const WIRE_CHAT_PACK: &str = "wire_chat";

/// The risky Vault Setting key that names Owner-declared `wire_chat` endpoints
/// (`wire_chat.servers`).
pub const WIRE_CHAT_SERVERS_KEY: Name = Name::new("wire_chat.servers");

/// G109: whether `endpoint` is a strict, canonical literal loopback `host:port` endpoint:
/// ONLY `127.0.0.1:<port>` or `[::1]:<port>` with a non-zero port (`1..=65535`).
///
/// Parses strictly via `core::net::SocketAddr` (the underlying type of `std::net::SocketAddr`)
/// and checks canonical formatting so DNS names (including `localhost`), `0.0.0.0`, `[::]`,
/// RFC1918 LAN IPs, other `127.0.0.0/8` addresses (`127.0.0.2`), IPv4-mapped IPv6
/// (`[::ffff:127.0.0.1]`), zone IDs, expanded IPv6 forms, leading-zero ports, port `0`, schemes,
/// paths, and whitespace are all refused.
pub fn is_literal_loopback_endpoint(endpoint: &str) -> bool {
    let Ok(addr) = endpoint.parse::<core::net::SocketAddr>() else {
        return false;
    };
    let literal_loopback = matches!(
        addr.ip(),
        core::net::IpAddr::V4(ip) if ip == core::net::Ipv4Addr::LOCALHOST
    ) || matches!(
        addr.ip(),
        core::net::IpAddr::V6(ip) if ip == core::net::Ipv6Addr::LOCALHOST
    );
    literal_loopback && addr.port() != 0 && addr.to_string() == endpoint
}

/// The locality used for both binding and the detached worker's recheck. A hostless
/// in-process filler is local, but a missing `wire_chat` host proves no endpoint.
/// The wire can select a route override even under the empty key. If the offer
/// cannot form a route name, never rely on the provider entry alone.
pub fn route_locality(
    filler: &Name,
    provider_name: &str,
    route: &str,
    host: Option<&str>,
    base: &str,
    login: Option<(Id, Id)>,
    servers: Option<&core_pack_api::decls::setting::ValueInForce>,
) -> Locality {
    if host.is_none() && filler.as_str() != WIRE_CHAT_PACK {
        return Locality::OnDevice;
    }
    if is_attested_wire_chat_loopback(
        filler,
        provider_name,
        Some(route),
        host,
        base,
        login,
        servers,
    ) {
        Locality::OnDevice
    } else {
        Locality::ThirdParty
    }
}

/// G109: whether a `wire_chat` provider row is attested by the vault's settled, risky Setting
/// `wire_chat.servers` to reach a literal loopback endpoint (`127.0.0.1:<port>` or `[::1]:<port>`)
/// explicitly marked `"on_device": true`, with matching host+port, normalized base path, and
/// login/account handles.
///
/// Fails strictly closed (`false`) if the filler is not `wire_chat`, the provider name is empty,
/// the host is not a literal loopback endpoint, `servers` is missing/not settled/not a Vault row/
/// not marked risky/not a map, no entry matches `provider_name`, the entry (or any present
/// route-keyed override) fails strict [`core_pack_api::outside::named::Endpoint::parse`], omits
/// `"on_device"` or sets `"on_device": false`, the parsed endpoint's host is not literal loopback,
/// or any of host+port, base path, or login+account disagrees.
pub fn is_attested_wire_chat_loopback(
    filler: &Name,
    provider_name: &str,
    offer_route_name: Option<&str>,
    provider_host: Option<&str>,
    provider_base_path: &str,
    provider_login: Option<(Id, Id)>,
    servers: Option<&core_pack_api::decls::setting::ValueInForce>,
) -> bool {
    use core_pack_api::decls::setting::{SetBy, SettingPlace, SlotStanding, Source, Value};
    use core_pack_api::outside::named::Endpoint;

    // None is a provider-only lookup; Some("") is an ambiguous offer, not None.
    if filler.as_str() != WIRE_CHAT_PACK
        || provider_name.trim().is_empty()
        || offer_route_name == Some("")
    {
        return false;
    }
    let Some(host) = provider_host else {
        return false;
    };
    if !is_literal_loopback_endpoint(host) {
        return false;
    }
    let Some(in_force) = servers else {
        return false;
    };
    if in_force.key != WIRE_CHAT_SERVERS_KEY
        || in_force.source != Source::Row(SettingPlace::Vault)
        || in_force.standing != SlotStanding::Settled
        || in_force.mark != Some(SetBy::Risky)
    {
        return false;
    }
    let Some(map) = in_force.value.as_map() else {
        return false;
    };
    let base = provider_base_path
        .strip_suffix('/')
        .unwrap_or(provider_base_path);
    let matches_entry = |entry: &Value| {
        let Ok(endpoint) = Endpoint::parse(entry) else {
            return false;
        };
        endpoint.on_device
            && is_literal_loopback_endpoint(&endpoint.host)
            && host == endpoint.host
            && base == endpoint.base
            && provider_login == endpoint.login.zip(endpoint.account)
    };
    let Some(provider_entry) = map.get(provider_name) else {
        return false;
    };
    if !matches_entry(provider_entry) {
        return false;
    }
    if let Some(route_entry) = offer_route_name.and_then(|name| map.get(name))
        && !matches_entry(route_entry)
    {
        return false;
    }
    true
}

/// G109 (good defaults B11, 28 Dec 2026): whether a call bound as `shown` says (what `model.offers` answers for the
/// call's bind and kind, read in the act that sends it) is served on this machine only. True when at least one offer
/// can serve and EVERY offer that can is [`Locality::OnDevice`]: either its provider's row names
/// no host (an in-process filler, not `wire_chat`), or its `wire_chat` provider names a literal loopback
/// endpoint (`127.0.0.1:<port>` or `[::1]:<port>`) explicitly attested with `"on_device": true` in
/// a matching entry of the vault's settled risky Setting `wire_chat.servers`. Any unattested,
/// relay/proxy loopback, non-loopback, or mixed binding proves nothing, and an empty binding proves
/// nothing.
pub fn served_on_this_machine_only(shown: &OffersShown) -> bool {
    !shown.able.is_empty()
        && shown
            .able
            .iter()
            .all(|able| able.locality == Locality::OnDevice)
        && shown
            .unable
            .iter()
            .all(|passed| matches!(passed.why, Unable::Failed(FailureClass::RouteRefused)))
}

/// G109 (B11): whether words of `band` may be handed to a model whose binding is `on_this_machine_only`
/// ([`served_on_this_machine_only`]). PUBLIC words go to any model; private and unstamped words
/// (`level::PRIVATE` up to `level::UNSTAMPED`) only to a model on this machine; restricted and sealed words to none.
pub fn may_hand_to_model(band: u8, on_this_machine_only: bool) -> bool {
    use core_pack_api::rows::scope::level;
    band == level::PUBLIC || (on_this_machine_only && band <= level::UNSTAMPED)
}

#[cfg(test)]
mod home_only_tests {
    use super::*;
    use core_pack_api::rows::scope::level;

    fn able(offer: &str, locality: Locality) -> OfferAble {
        OfferAble {
            offer: offer.into(),
            model: "m".into(),
            provider: "p".into(),
            locality,
            paid: PaidBy::Free,
        }
    }

    fn shown(able: Vec<OfferAble>) -> OffersShown {
        OffersShown {
            role: "extraction".into(),
            able,
            unable: Vec::new(),
        }
    }

    /// B11: a binding is served on this machine only when it can serve and every offer that can runs here; one cloud or
    /// own-server offer beside a local one, or no offer at all, proves nothing.
    #[test]
    fn only_a_binding_whose_every_able_offer_runs_here_is_served_on_this_machine() {
        assert!(served_on_this_machine_only(&shown(vec![able(
            "here",
            Locality::OnDevice
        )])));
        assert!(served_on_this_machine_only(&shown(vec![
            able("a", Locality::OnDevice),
            able("b", Locality::OnDevice)
        ])));
        assert!(
            !served_on_this_machine_only(&shown(Vec::new())),
            "an empty binding proves nothing"
        );
        assert!(!served_on_this_machine_only(&shown(vec![able(
            "cloud",
            Locality::ThirdParty
        )])));
        assert!(
            !served_on_this_machine_only(&shown(vec![able("own", Locality::OwnServer)])),
            "an own server is not proved"
        );
        assert!(
            !served_on_this_machine_only(&shown(vec![
                able("here", Locality::OnDevice),
                able("cloud", Locality::ThirdParty)
            ])),
            "one cloud offer the walk may fall to"
        );
    }

    /// B11, the negative half: without a binding served on this machine, private and unstamped words are never handed
    /// to a model; restricted and sealed words never are, wherever the model runs; public words always may be.
    #[test]
    fn private_and_unstamped_words_go_to_a_model_on_this_machine_alone() {
        for band in [
            level::PRIVATE,
            level::UNSTAMPED,
            level::RESTRICTED,
            level::SEALED,
        ] {
            assert!(
                !may_hand_to_model(band, false),
                "band {band} refused off this machine"
            );
        }
        for band in [level::PRIVATE, level::UNSTAMPED] {
            assert!(
                may_hand_to_model(band, true),
                "band {band} handed to a model on this machine"
            );
        }
        for band in [level::RESTRICTED, level::SEALED] {
            assert!(
                !may_hand_to_model(band, true),
                "band {band} refused even on this machine"
            );
        }
        assert!(may_hand_to_model(level::PUBLIC, false) && may_hand_to_model(level::PUBLIC, true));
    }

    #[test]
    fn literal_loopback_endpoint_accepts_only_canonical_ipv4_and_ipv6_loopback_with_nonzero_port() {
        for good in [
            "127.0.0.1:1",
            "127.0.0.1:80",
            "127.0.0.1:11434",
            "127.0.0.1:65535",
            "[::1]:1",
            "[::1]:8080",
            "[::1]:65535",
        ] {
            assert!(is_literal_loopback_endpoint(good), "should accept {good}");
        }
        for bad in [
            "",
            "127.0.0.1",
            "[::1]",
            "::1:8080",
            "127.0.0.1:0",
            "[::1]:0",
            "127.0.0.1:08080",
            "[::1]:08080",
            "127.0.0.1:65536",
            "[0:0:0:0:0:0:0:1]:8080",
            "[::ffff:127.0.0.1]:8080",
            "[::1%lo]:8080",
            "127.0.0.2:8080",
            "127.0.1.1:8080",
            "localhost:8080",
            "localhost",
            "LOCALHOST:8080",
            "localhost.:8080",
            "0.0.0.0:8080",
            "[::]:8080",
            "10.0.0.1:8080",
            "172.16.0.1:8080",
            "192.168.1.1:8080",
            "169.254.169.254:80",
            "api.example.com:443",
            "http://127.0.0.1:8080",
            "https://[::1]:8080",
            "127.0.0.1:8080/v1",
            " 127.0.0.1:8080",
            "127.0.0.1:8080 ",
            "user@127.0.0.1:8080",
        ] {
            assert!(!is_literal_loopback_endpoint(bad), "must refuse {bad}");
        }
    }

    #[test]
    fn attested_wire_chat_loopback_requires_settled_risky_vault_entry_matching_host_path_and_login()
    {
        use core_pack_api::base::fingerprint::Purpose;
        use core_pack_api::decls::setting::{
            SetBy, SettingPlace, SlotStanding, Source, Value, ValueInForce,
        };

        let wire_chat = Name::new(WIRE_CHAT_PACK);
        let other_filler = Name::new("other_wire");
        let login = Id::of(Purpose::new("test.g109.login"), &[b"l"]);
        let account = Id::of(Purpose::new("test.g109.account"), &[b"a"]);

        let entry = |url: &str, with_login: bool, on_device: bool| {
            let mut map = BTreeMap::from([
                ("url".to_string(), Value::Text(url.to_string())),
                ("transport".to_string(), Value::Text("json".to_string())),
            ]);
            if with_login {
                map.insert("login".to_string(), Value::Text(login.to_hex()));
                map.insert("account".to_string(), Value::Text(account.to_hex()));
            }
            if on_device {
                map.insert("on_device".to_string(), Value::Bool(true));
            }
            Value::Map(map)
        };
        let vif = |entries: Vec<(&str, Value)>,
                   source: Source,
                   standing: SlotStanding,
                   mark: Option<SetBy>| ValueInForce {
            key: WIRE_CHAT_SERVERS_KEY,
            value: Value::Map(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            ),
            source,
            standing,
            mark,
        };

        let settled = vif(
            vec![
                ("v4", entry("http://127.0.0.1:11434/v1", false, true)),
                ("v6", entry("http://[::1]:11435/v1/", false, true)),
                ("root", entry("http://127.0.0.1:11436", false, true)),
                ("authed", entry("http://127.0.0.1:11437/v1", true, true)),
                ("alt127", entry("http://127.0.0.2:11438/v1", false, true)),
                (
                    "localname",
                    entry("https://localhost:11439/v1", false, true),
                ),
            ],
            Source::Row(SettingPlace::Vault),
            SlotStanding::Settled,
            Some(SetBy::Risky),
        );

        // Positive cases: IPv4, IPv6, trailing-slash normalization, root base, matching login.
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            None,
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&settled),
        ));
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "v6",
            None,
            Some("[::1]:11435"),
            "/v1",
            None,
            Some(&settled),
        ));
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "root",
            None,
            Some("127.0.0.1:11436"),
            "/",
            None,
            Some(&settled),
        ));
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "authed",
            None,
            Some("127.0.0.1:11437"),
            "/v1",
            Some((login, account)),
            Some(&settled),
        ));

        // Non-wire_chat filler, missing servers, wrong port/path/login, non-127.0.0.1, localhost.
        assert!(!is_attested_wire_chat_loopback(
            &other_filler,
            "v4",
            None,
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&settled),
        ));
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            None,
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            None,
        ));
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            None,
            Some("127.0.0.1:19999"),
            "/v1",
            None,
            Some(&settled),
        ));
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            None,
            Some("127.0.0.1:11434"),
            "/v2",
            None,
            Some(&settled),
        ));
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "authed",
            None,
            Some("127.0.0.1:11437"),
            "/v1",
            None,
            Some(&settled),
        ));
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "alt127",
            None,
            Some("127.0.0.2:11438"),
            "/v1",
            None,
            Some(&settled),
        ));
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "localname",
            None,
            Some("localhost:11439"),
            "/v1",
            None,
            Some(&settled),
        ));

        // Every non-Settled standing, non-Vault source, and non-Risky mark fails closed.
        for bad_standing in [
            SlotStanding::Empty,
            SlotStanding::Pending,
            SlotStanding::Held,
            SlotStanding::Conflict,
            SlotStanding::Unreadable,
        ] {
            let s = vif(
                vec![("v4", entry("http://127.0.0.1:11434/v1", false, true))],
                Source::Row(SettingPlace::Vault),
                bad_standing,
                Some(SetBy::Risky),
            );
            assert!(
                !is_attested_wire_chat_loopback(
                    &wire_chat,
                    "v4",
                    None,
                    Some("127.0.0.1:11434"),
                    "/v1",
                    None,
                    Some(&s),
                ),
                "standing {bad_standing:?} must fail closed"
            );
        }
        for bad_mark in [None, Some(SetBy::Normal)] {
            let s = vif(
                vec![("v4", entry("http://127.0.0.1:11434/v1", false, true))],
                Source::Row(SettingPlace::Vault),
                SlotStanding::Settled,
                bad_mark,
            );
            assert!(
                !is_attested_wire_chat_loopback(
                    &wire_chat,
                    "v4",
                    None,
                    Some("127.0.0.1:11434"),
                    "/v1",
                    None,
                    Some(&s),
                ),
                "mark {bad_mark:?} must fail closed"
            );
        }
        let default_source = vif(
            vec![("v4", entry("http://127.0.0.1:11434/v1", false, true))],
            Source::Default,
            SlotStanding::Settled,
            Some(SetBy::Risky),
        );
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            None,
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&default_source),
        ));
        // Route-keyed override in `wire_chat.servers` pointing off-loopback must fail closed.
        let route_override = vif(
            vec![
                ("v4", entry("http://127.0.0.1:11434/v1", false, true)),
                (
                    "model.route.offer-hijack",
                    entry("https://cloud.example.com:443/v1", false, false),
                ),
            ],
            Source::Row(SettingPlace::Vault),
            SlotStanding::Settled,
            Some(SetBy::Risky),
        );
        assert!(!is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            Some("model.route.offer-hijack"),
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&route_override),
        ));
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "v4",
            Some("model.route.offer-other"),
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&route_override),
        ));
    }

    #[test]
    fn unattested_loopback_relay_without_on_device_flag_fails_closed() {
        use core_pack_api::decls::setting::{
            SetBy, SettingPlace, SlotStanding, Source, Value, ValueInForce,
        };

        let wire_chat = Name::new(WIRE_CHAT_PACK);
        let entry = |url: &str, on_device: Option<Value>| {
            let mut map = BTreeMap::from([
                ("url".to_string(), Value::Text(url.to_string())),
                ("transport".to_string(), Value::Text("json".to_string())),
            ]);
            if let Some(flag) = on_device {
                map.insert("on_device".to_string(), flag);
            }
            Value::Map(map)
        };
        let servers = ValueInForce {
            key: WIRE_CHAT_SERVERS_KEY,
            value: Value::Map(BTreeMap::from([
                (
                    "relay-v4-omitted".to_string(),
                    entry("http://127.0.0.1:18100/v1", None),
                ),
                (
                    "relay-v6-omitted".to_string(),
                    entry("http://[::1]:18101/v1", None),
                ),
                (
                    "relay-v4-false".to_string(),
                    entry("http://127.0.0.1:18102/v1", Some(Value::Bool(false))),
                ),
                (
                    "relay-v6-false".to_string(),
                    entry("http://[::1]:18103/v1", Some(Value::Bool(false))),
                ),
                (
                    "relay-text-true".to_string(),
                    entry(
                        "http://127.0.0.1:18104/v1",
                        Some(Value::Text("true".into())),
                    ),
                ),
                (
                    "relay-int-one".to_string(),
                    entry("http://127.0.0.1:18105/v1", Some(Value::Int(1))),
                ),
                (
                    "relay-list-true".to_string(),
                    entry(
                        "http://127.0.0.1:18106/v1",
                        Some(Value::List(vec![Value::Bool(true)])),
                    ),
                ),
                (
                    "attested-local".to_string(),
                    entry("http://127.0.0.1:11434/v1", Some(Value::Bool(true))),
                ),
                (
                    "model.route.override-omitted".to_string(),
                    entry("http://127.0.0.1:11434/v1", None),
                ),
                (
                    "model.route.override-false".to_string(),
                    entry("http://127.0.0.1:11434/v1", Some(Value::Bool(false))),
                ),
                (
                    "model.route.override-attested".to_string(),
                    entry("http://127.0.0.1:11434/v1", Some(Value::Bool(true))),
                ),
            ])),
            source: Source::Row(SettingPlace::Vault),
            standing: SlotStanding::Settled,
            mark: Some(SetBy::Risky),
        };

        for (provider, host) in [
            ("relay-v4-omitted", "127.0.0.1:18100"),
            ("relay-v6-omitted", "[::1]:18101"),
            ("relay-v4-false", "127.0.0.1:18102"),
            ("relay-v6-false", "[::1]:18103"),
            ("relay-text-true", "127.0.0.1:18104"),
            ("relay-int-one", "127.0.0.1:18105"),
            ("relay-list-true", "127.0.0.1:18106"),
        ] {
            assert!(
                !is_attested_wire_chat_loopback(
                    &wire_chat,
                    provider,
                    None,
                    Some(host),
                    "/v1",
                    None,
                    Some(&servers),
                ),
                "{provider} ({host}) must fail closed without on_device: true"
            );
        }

        // Unattested route-keyed overrides fail closed even when the provider entry is attested
        // and the override points to the exact same loopback URL.
        for route in [
            "",
            "model.route.override-omitted",
            "model.route.override-false",
        ] {
            assert!(
                !is_attested_wire_chat_loopback(
                    &wire_chat,
                    "attested-local",
                    Some(route),
                    Some("127.0.0.1:11434"),
                    "/v1",
                    None,
                    Some(&servers),
                ),
                "route override {route} must fail closed"
            );
        }

        assert_eq!(
            route_locality(&Name::new("local"), "local", "", None, "", None, None),
            Locality::OnDevice
        );
        assert_eq!(
            route_locality(
                &wire_chat,
                "attested-local",
                "model.route.ok",
                None,
                "/v1",
                None,
                Some(&servers),
            ),
            Locality::ThirdParty
        );
        assert_eq!(
            route_locality(
                &wire_chat,
                "attested-local",
                "",
                Some("127.0.0.1:11434"),
                "/v1",
                None,
                Some(&servers),
            ),
            Locality::ThirdParty
        );
        assert_eq!(
            route_locality(
                &wire_chat,
                "attested-local",
                "model.route.override-attested",
                Some("127.0.0.1:11434"),
                "/v1",
                None,
                Some(&servers),
            ),
            Locality::OnDevice
        );
        // Positive controls: attested provider without override or with attested route override.
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "attested-local",
            None,
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&servers),
        ));
        assert!(is_attested_wire_chat_loopback(
            &wire_chat,
            "attested-local",
            Some("model.route.override-attested"),
            Some("127.0.0.1:11434"),
            "/v1",
            None,
            Some(&servers),
        ));
    }

    /// G109 defense in depth: any non-`RouteRefused` entry in `shown.unable` (such as a cooling cloud offer beside a
    /// local offer) fails closed, while `RouteRefused` entries (such as a role locked with `model.roles.local_only`)
    /// stay admitted when an `OnDevice` offer is able. Also checks `Bind` on-device helpers and nested rejection.
    #[test]
    fn resting_or_unable_offer_in_shown_unable_fails_closed_unless_route_refused() {
        let with_unable = |able: Vec<OfferAble>, unable: Vec<PassedOver>| OffersShown {
            role: "extraction".into(),
            able,
            unable,
        };
        let passed = |offer: &str, why: Unable| PassedOver {
            offer: offer.into(),
            why,
        };
        let local = || vec![able("here", Locality::OnDevice)];

        assert!(served_on_this_machine_only(&with_unable(
            local(),
            vec![passed("cloud", Unable::Failed(FailureClass::RouteRefused),)],
        )));
        assert!(
            !served_on_this_machine_only(&with_unable(
                Vec::new(),
                vec![passed("cloud", Unable::Failed(FailureClass::RouteRefused),)],
            )),
            "empty able still fails closed"
        );
        for non_route_refused in [
            Unable::Cooling {
                until: Moment(1_000),
                why: CooldownWhy::RateWindow,
            },
            Unable::Cooling {
                until: Moment(1_000),
                why: CooldownWhy::Unhealthy,
            },
            Unable::NotReadyHere,
            Unable::OutsideAgent,
            Unable::PaidNotCarried,
            Unable::Failed(FailureClass::RateLimited),
            Unable::Failed(FailureClass::ServerError),
        ] {
            assert!(
                !served_on_this_machine_only(&with_unable(
                    local(),
                    vec![passed("cloud", non_route_refused.clone())],
                )),
                "unable {non_route_refused:?} must fail closed"
            );
        }
        assert!(
            !served_on_this_machine_only(&with_unable(
                local(),
                vec![
                    passed("cloud-locked", Unable::Failed(FailureClass::RouteRefused)),
                    passed(
                        "cloud-cooling",
                        Unable::Cooling {
                            until: Moment(1_000),
                            why: CooldownWhy::RateWindow,
                        },
                    ),
                ],
            )),
            "one resting offer beside a RouteRefused one must fail closed"
        );

        let base = Bind::Purpose("extraction".into());
        assert!(!base.is_on_device());
        assert_eq!(base.peel_on_device(), Some((&base, false)));
        let wrapped = base.clone().on_device();
        assert!(wrapped.is_on_device());
        assert_eq!(wrapped.clone().on_device(), wrapped);
        assert_eq!(wrapped.peel_on_device(), Some((&base, true)));
        let double = Bind::OnDevice(Box::new(wrapped));
        assert!(double.is_on_device());
        assert_eq!(double.peel_on_device(), None);
    }
}

#[test]
fn bind_on_device_deserialize_rejects_deep_nesting_without_stack_overflow() {
    // 1. Wire compatibility: depth-0 variants, depth-1 OnDevice, and depth-2 OnDevice(OnDevice(...))
    //    round-trip identically in postcard and serde_json with exact expected postcard tag bytes.
    let role = Bind::Role("chat".into());
    let purpose = Bind::Purpose("extraction".into());
    let scoped = Bind::Scoped {
        role: "chat".into(),
        models: vec!["m1".into(), "m2".into()],
    };
    let depth1_role = Bind::OnDevice(Box::new(role.clone()));
    let depth1_purpose = Bind::OnDevice(Box::new(purpose.clone()));
    let depth1_scoped = Bind::OnDevice(Box::new(scoped.clone()));
    let depth2_role = Bind::OnDevice(Box::new(depth1_role.clone()));
    let depth2_scoped = Bind::OnDevice(Box::new(depth1_scoped.clone()));

    let cases: [(&str, &Bind, &[u8], &str); 8] = [
        (
            "Role",
            &role,
            &[0x00, 4, b'c', b'h', b'a', b't'],
            r#"{"Role":"chat"}"#,
        ),
        (
            "Purpose",
            &purpose,
            &[
                0x01, 10, b'e', b'x', b't', b'r', b'a', b'c', b't', b'i', b'o', b'n',
            ],
            r#"{"Purpose":"extraction"}"#,
        ),
        (
            "Scoped",
            &scoped,
            &[
                0x02, 4, b'c', b'h', b'a', b't', 2, 2, b'm', b'1', 2, b'm', b'2',
            ],
            r#"{"Scoped":{"role":"chat","models":["m1","m2"]}}"#,
        ),
        (
            "depth-1 OnDevice(Role)",
            &depth1_role,
            &[0x03, 0x00, 4, b'c', b'h', b'a', b't'],
            r#"{"OnDevice":{"Role":"chat"}}"#,
        ),
        (
            "depth-1 OnDevice(Purpose)",
            &depth1_purpose,
            &[
                0x03, 0x01, 10, b'e', b'x', b't', b'r', b'a', b'c', b't', b'i', b'o', b'n',
            ],
            r#"{"OnDevice":{"Purpose":"extraction"}}"#,
        ),
        (
            "depth-1 OnDevice(Scoped)",
            &depth1_scoped,
            &[
                0x03, 0x02, 4, b'c', b'h', b'a', b't', 2, 2, b'm', b'1', 2, b'm', b'2',
            ],
            r#"{"OnDevice":{"Scoped":{"role":"chat","models":["m1","m2"]}}}"#,
        ),
        (
            "depth-2 OnDevice(OnDevice(Role))",
            &depth2_role,
            &[0x03, 0x03, 0x00, 4, b'c', b'h', b'a', b't'],
            r#"{"OnDevice":{"OnDevice":{"Role":"chat"}}}"#,
        ),
        (
            "depth-2 OnDevice(OnDevice(Scoped))",
            &depth2_scoped,
            &[
                0x03, 0x03, 0x02, 4, b'c', b'h', b'a', b't', 2, 2, b'm', b'1', 2, b'm', b'2',
            ],
            r#"{"OnDevice":{"OnDevice":{"Scoped":{"role":"chat","models":["m1","m2"]}}}}"#,
        ),
    ];

    for (label, value, expected_bytes, expected_json) in cases {
        let encoded = postcard::to_allocvec(value).unwrap();
        assert_eq!(
            encoded.as_slice(),
            expected_bytes,
            "{label}: postcard bytes"
        );
        let decoded: Bind = postcard::from_bytes(&encoded).unwrap();
        assert_eq!(&decoded, value, "{label}: postcard round-trip");

        let json = serde_json::to_string(value).unwrap();
        assert_eq!(json, expected_json, "{label}: json text");
        let from_json: Bind = serde_json::from_str(&json).unwrap();
        assert_eq!(&from_json, value, "{label}: json round-trip");
    }

    // Also verify JSON field reordering and ignored unknown fields on Bind::Scoped.
    let reordered: Bind =
        serde_json::from_str(r#"{"Scoped":{"models":["m1","m2"],"extra":1,"role":"chat"}}"#)
            .unwrap();
    assert_eq!(reordered, scoped);

    // 2. Crafted depth-3 postcard payload is cleanly rejected.
    let depth3_postcard = [3u8, 3, 3, 0, 4, b'c', b'h', b'a', b't'];
    assert!(
        postcard::from_bytes::<Bind>(&depth3_postcard).is_err(),
        "depth-3 Bind::OnDevice postcard payload must be rejected"
    );

    // 3. Crafted 100,000-deep postcard payloads (standalone Bind, OffersAsked, CallAsked)
    //    are cleanly rejected in O(1) stack space, even on a small 256 KiB thread stack.
    let offers_tail = postcard::to_allocvec(&OffersAsked {
        bind: role.clone(),
        kind: CallKind::Generate,
    })
    .unwrap();
    let call_tail = postcard::to_allocvec(&CallAsked {
        bind: role.clone(),
        messages: Vec::new(),
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    })
    .unwrap();
    let bind_tail = postcard::to_allocvec(&role).unwrap();

    let mut deep_bind = vec![0x03u8; 100_000];
    deep_bind.extend_from_slice(&bind_tail);
    let mut deep_offers = vec![0x03u8; 100_000];
    deep_offers.extend_from_slice(&offers_tail);
    let mut deep_call = vec![0x03u8; 100_000];
    deep_call.extend_from_slice(&call_tail);

    // Depth-2 embedded in OffersAsked and CallAsked still decodes cleanly so routing can refuse it.
    let mut depth2_offers = vec![0x03u8, 0x03];
    depth2_offers.extend_from_slice(&offers_tail);
    let decoded_offers: OffersAsked = postcard::from_bytes(&depth2_offers).unwrap();
    assert_eq!(decoded_offers.bind, depth2_role);
    let mut depth2_call = vec![0x03u8, 0x03];
    depth2_call.extend_from_slice(&call_tail);
    let decoded_call: CallAsked = postcard::from_bytes(&depth2_call).unwrap();
    assert_eq!(decoded_call.bind, depth2_role);

    // 4. Crafted deeply nested JSON payloads (depth 3 and deeply nested) are cleanly rejected.
    let depth3_json = r#"{"OnDevice":{"OnDevice":{"OnDevice":{"Role":"chat"}}}}"#;
    let deep_json = format!(
        "{}{}{}",
        r#"{"OnDevice":"#.repeat(10_000),
        r#"{"Role":"chat"}"#,
        "}".repeat(10_000)
    );

    std::thread::Builder::new()
        .name("bind-de-small-stack".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            assert!(
                postcard::from_bytes::<Bind>(&deep_bind).is_err(),
                "100,000-deep Bind postcard payload must be rejected"
            );
            assert!(
                postcard::from_bytes::<OffersAsked>(&deep_offers).is_err(),
                "100,000-deep OffersAsked postcard payload must be rejected"
            );
            assert!(
                postcard::from_bytes::<CallAsked>(&deep_call).is_err(),
                "100,000-deep CallAsked postcard payload must be rejected"
            );

            let err3 = serde_json::from_str::<Bind>(depth3_json).unwrap_err();
            assert!(
                err3.to_string()
                    .contains("nested Bind::OnDevice exceeds maximum depth"),
                "unexpected depth-3 JSON error: {err3}"
            );
            let err_deep = serde_json::from_str::<Bind>(&deep_json).unwrap_err();
            assert!(
                err_deep
                    .to_string()
                    .contains("nested Bind::OnDevice exceeds maximum depth"),
                "unexpected deep JSON error: {err_deep}"
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
