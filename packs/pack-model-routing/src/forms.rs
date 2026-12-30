//! Every form the pack's verbs and its port carry. Encoded with postcard, fields in the order written here; a field
//! that is JSON (a tool's input, a schema, a parameter) travels as JSON TEXT in a `String`, because postcard carries
//! no free-form value. The core never reads these. The rows of the pack's tables are in `forms/rows.rs`.
//!
//! The forms another crate sends or reads stand in the crates of the published forms, which this pack publishes and
//! names again here: the port's in `forms-model-slot`, a call's, an attempt's and the offers' in `forms-model-call`. A
//! filler of `model.slot` and every calling pack build against those two alone. They are the old wire-neutral protocol
//! (old `crates/oneiron-model/src/llm/protocol.rs`, `error.rs`, `backend.rs`): the ordered parts, the stream events and
//! the failure classes are kept; the backend trait became the port's two operations. What this pack JUDGES of them (the
//! class of a refused fill, what the walk does after a class) are functions here.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::{FieldDecl, FormDecl, FormShape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use crate::continuation::{ContinuationReply, ContinuationRequest};
pub use forms_model_call::{
    AttemptAnswered, AttemptAnsweredWithHost, AttemptAsked, Bind, Bound, CallAnswered,
    CallAnsweredWithHost, CallAsked, CallKind, Failure, FailureClass, Finish, ImageContent,
    InputUsage, Locality, Message, OfferAble, OfferRoute, OffersAsked, OffersShown,
    OffersShownOnRoutes, OffersWithContexts, OutputUsage, Part, PassedOver, ReasoningKind, Role,
    ServedBy, SlotAnswer, SpentKind, Terminal, ToolSpec, Unable, Usage, WIRE_CHAT_PACK,
    WIRE_CHAT_SERVERS_KEY, is_attested_wire_chat_loopback, is_literal_loopback_endpoint,
};
pub use forms_model_slot::{
    LoginHandle, ModelHere, ModelLimits, Route, SlotDescribed, SlotRequest, SlotRequestOnRoute,
    StreamEvent,
};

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
    /// [`super::OfferRow`]; one that states nothing behind its six fields has the bytes of a [`super::Offer`].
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
    /// [`super::CatalogueForLeadAsk`].
    pub const CATALOGUE_FOR_LEAD_ASK: Name = Name::new("model.form.catalogue_for_lead_ask");
    /// [`super::CatalogueForLeadAnswer`].
    pub const CATALOGUE_FOR_LEAD_ANSWER: Name = Name::new("model.form.catalogue_for_lead_answer");
}

/// The ceilings on what a caller, a filler or a catalogue row can choose. No Setting lifts them.
pub mod bounds {
    /// The longest name of a role, a purpose, an offer, a provider, a model or a season, the longest prefix of an
    /// offer, and the longest name and the longest value of a body field it states, in bytes.
    pub const NAME_BYTES: usize = 200;
    /// The most offers one role is bound to, the most roles of one season, and the most body fields an offer states for
    /// questions or for documents.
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

/// The limits a request carries for this model, copied from its catalogue row; the provider's own ceiling is not the
/// model's to say.
pub fn limits_of(model: &Model) -> ModelLimits {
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

/// The raw spellings of a tool declaration or choice, by the names the OpenAI-compatible, Anthropic and Gemini wires
/// read (old `crates/oneiron-model/src/llm/catalog.rs`, `raw_control_capability`): each needs tool calling. A
/// provider cache reference may carry tools the request cannot see, so it needs tool calling too.
pub const RAW_TOOL_CONTROLS: [&str; 10] = [
    "tools",
    "tool_choice",
    "functions",
    "function_call",
    "parallel_tool_calls",
    "mcp_servers",
    "toolConfig",
    "tool_config",
    "cachedContent",
    "cached_content",
];

/// The raw spellings of a JSON reply or its schema: each needs the JSON response ability.
pub const RAW_JSON_CONTROLS: [&str; 8] = [
    "structured_outputs",
    "output_format",
    "guided_json",
    "json_schema",
    "responseSchema",
    "response_schema",
    "responseJsonSchema",
    "response_json_schema",
];

/// The ability a raw parameter needs of the offer's model, by its name and its value as JSON text (old
/// `raw_control_capability`): a raw spelling of a typed control needs the ability the typed field needs. `None`: the
/// parameter is no such spelling, or its value asks for plain text.
pub fn raw_control_needs(name: &str, value: &str) -> Option<ModelAbility> {
    let value =
        || serde_json::from_str::<serde_json::Value>(value).unwrap_or(serde_json::Value::Null);
    let json = |asks: bool| asks.then_some(ModelAbility::JsonResponse);
    match name {
        name if RAW_TOOL_CONTROLS.contains(&name) => Some(ModelAbility::ToolCalling),
        name if RAW_JSON_CONTROLS.contains(&name) => Some(ModelAbility::JsonResponse),
        "response_format" => {
            json(value().get("type").and_then(serde_json::Value::as_str) != Some("text"))
        }
        "output_config" => json(value().get("format").is_some()),
        "responseMimeType" | "response_mime_type" => json(value().as_str() != Some("text/plain")),
        _ => None,
    }
}

/// The raw spellings a model of these limits is admitted, whatever their value: what a request names for its filler.
pub fn raw_controls_admitted(limits: &ModelLimits) -> Vec<String> {
    let tools = RAW_TOOL_CONTROLS.iter().filter(|_| limits.tool_calling);
    tools
        .chain(RAW_JSON_CONTROLS.iter().filter(|_| limits.json_response))
        .map(|name| name.to_string())
        .collect()
}

/// The parameter that names, as a JSON array of names, the parameters only a model on the owner's own server or on
/// this device is sent (an answer cap, sampling). It never reaches a filler itself. TODAY NO FILLER IS SENT THEM: no
/// route of a fill is attested (need G35), so every attempt strips them as for a third party.
pub const OWN_SERVER_ONLY_PARAM: &str = "own_server_only";

/// The parameters a filler is sent for an offer of this locality (old `LlmRequest::wire_params`): the call's
/// parameters less [`OWN_SERVER_ONLY_PARAM`], and, for a third party's offer, less those it names. `None` when that
/// parameter is not a JSON array of names: the request itself is wrong.
pub fn wire_params(
    params: &BTreeMap<String, String>,
    locality: Locality,
) -> Option<BTreeMap<String, String>> {
    let own_server_only: Vec<String> = match params.get(OWN_SERVER_ONLY_PARAM) {
        None => Vec::new(),
        Some(names) => serde_json::from_str(names).ok()?,
    };
    let hosted = locality == Locality::ThirdParty;
    Some(
        params
            .iter()
            .filter(|(name, _)| {
                name.as_str() != OWN_SERVER_ONLY_PARAM
                    && !(hosted && own_server_only.contains(name))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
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

/// Only a failure of the request itself ends a call; every other class hands on (old `models/walk.rs`,
/// `ends_call`); a cut after the send is not known.
pub fn after(class: FailureClass) -> AfterFailure {
    use FailureClass::*;
    match class {
        InvalidRequest | ContextExceeded | ContentFiltered | Unsupported => AfterFailure::EndCall,
        CutAfterSend => AfterFailure::NotKnown,
        RateLimited | QuotaSpent | ServerError | Timeout | NotSent | RouteRefused | Auth
        | SeatSignedOut | Empty => AfterFailure::HandOn,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The kinds of call, and the two attempt verbs
// ---------------------------------------------------------------------------------------------------------------

/// The words of the Gate that refuse a fill at its door, BEFORE the filler's entry ran: the port names no such
/// filler, the pack is not installed or is halted, the calling verb lists no such operation, the caller holds no
/// power for the entry. They are the ONLY refusals of a fill that prove nothing was handed to the filler.
pub const FILL_REFUSED_BEFORE_ITS_ENTRY: [&str; 7] = [
    "gate.port_names_no_filler",
    "gate.not_a_filler",
    "gate.port_operation_not_declared",
    "gate.nested_too_deep",
    "pack.not_installed",
    "pack.route_halted",
    "grant.missing_power",
];

/// The words of the scope that refuse a fill at the same door: the caller is no member of the place, or its role
/// lacks the power. A refused route, which a client may try again.
pub const FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY: [&str; 2] =
    ["scope.not_a_member", "scope.role_lacks_power"];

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

/// An attempt as its verb reads it: the four fields of [`AttemptAsked`], which other packs write in full, then the
/// mark of a rung. The bytes of an attempt that is no rung are the bytes of its `AttemptAsked`.
// OWN FORM: the mark is between this pack's walk and its own attempt verbs; no other pack writes it.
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

// ---------------------------------------------------------------------------------------------------------------
// The read of offers, and the choice
// ---------------------------------------------------------------------------------------------------------------

/// The first segments of every route's name: `model.route.<offer's name>`.
pub const ROUTE_NAME_PREFIX: &str = "model.route.";

/// The name of the route an offer's requests leave by: `model.route.<offer's name>`, one per offer. Empty when the
/// offer's name forms no name (`a-z`, `0-9`, `_`, `-`, joined by `.`).
pub fn route_name_of(offer: &str) -> String {
    Name::parse(&format!("{ROUTE_NAME_PREFIX}{offer}"))
        .map(|name| name.as_str().to_string())
        .unwrap_or_default()
}

/// Reads an answer of `model.offers` WHOLE, as far as [`OffersShownOnRoutes`] goes: its bytes and nothing after them
/// (an answer from before the contexts), or its bytes and then exactly one context for each able offer. `None` for any
/// other end: a reader that takes no byte it does not know stays as strict as it was.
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
    w.form::<OfferRow>(names::OFFER);
    w.form::<Season>(names::SEASON);
    w.form::<Named>(names::NAMED);
    w.form::<RowsChanged>(names::ROWS_CHANGED);
    w.form::<HealReport>(names::HEAL_REPORT);
    w.form::<HealCount>(names::HEAL_COUNT);
    w.form::<ContinuationRequest>(names::CONTINUATION);
    w.form::<ContinuationReply>(names::CONTINUATIONS);
    w.form::<CatalogueForLeadAsk>(names::CATALOGUE_FOR_LEAD_ASK);
    w.form::<CatalogueForLeadAnswer>(names::CATALOGUE_FOR_LEAD_ANSWER);
}

/// Request of `model.catalogue.for_lead`: a lead, a Grant, and a power of the asking pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueForLeadAsk {
    pub lead: Id,
    pub grant: Id,
    pub power: Name,
}

/// One offer row returned by `model.catalogue.for_lead`, with its place and version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueOfferRow {
    pub place: Place,
    pub version: Id,
    pub body: Vec<u8>,
}

/// One provider, model, or cooldown row returned by `model.catalogue.for_lead`, with its place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CataloguePlacedRow {
    pub place: Place,
    pub body: Vec<u8>,
}

/// The catalogue snapshot returned by `model.catalogue.for_lead` when the named Grant stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueForLead {
    pub roles: Option<Value>,
    pub rule_revision: Option<Id>,
    pub agent_models: Vec<String>,
    pub offers: Vec<CatalogueOfferRow>,
    pub providers: Vec<CataloguePlacedRow>,
    pub models: Vec<CataloguePlacedRow>,
    pub cooldowns: Vec<CataloguePlacedRow>,
    pub here: Vec<Vec<u8>>,
}

/// Answer of `model.catalogue.for_lead`: `None` when the named Grant does not stand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueForLeadAnswer {
    pub facts: Option<CatalogueForLead>,
}

/// Declared shapes of the forms of the `model.catalogue` port.
pub fn catalogue_form_decls() -> Vec<FormDecl> {
    let field = |name: &str, shape: FormShape| FieldDecl {
        name: name.to_string(),
        shape,
    };
    let opt = |shape: FormShape| FormShape::Optional(Box::new(shape));
    let list = |shape: FormShape| FormShape::List(Box::new(shape));
    let axis = || {
        FormShape::OneOf(vec![
            field("Whole", FormShape::Nothing),
            field("One", FormShape::Bytes),
        ])
    };
    let place = || {
        FormShape::Record(vec![
            field("world", FormShape::Bytes),
            field("facet", axis()),
            field("relationship", axis()),
            field("project", axis()),
        ])
    };
    let offer_row = FormShape::Record(vec![
        field("place", place()),
        field("version", FormShape::Bytes),
        field("body", FormShape::Bytes),
    ]);
    let placed_row = || {
        FormShape::Record(vec![
            field("place", place()),
            field("body", FormShape::Bytes),
        ])
    };
    let facts = FormShape::Record(vec![
        field("roles", opt(FormShape::Bytes)),
        field("rule_revision", opt(FormShape::Bytes)),
        field("agent_models", list(FormShape::Text)),
        field("offers", list(offer_row)),
        field("providers", list(placed_row())),
        field("models", list(placed_row())),
        field("cooldowns", list(placed_row())),
        field("here", list(FormShape::Bytes)),
    ]);
    vec![
        FormDecl {
            name: names::CATALOGUE_FOR_LEAD_ASK,
            shape: FormShape::Record(vec![
                field("lead", FormShape::Bytes),
                field("grant", FormShape::Bytes),
                field("power", FormShape::Text),
            ]),
        },
        FormDecl {
            name: names::CATALOGUE_FOR_LEAD_ANSWER,
            shape: FormShape::Record(vec![field("facts", opt(facts))]),
        },
    ]
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked
            .against(&crate::declaration())
            .unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}

#[cfg(test)]
mod host_of_an_answer {
    use super::*;
    use core_pack_api::base::fingerprint::{Id, Purpose};

    fn bytes<T: Serialize>(form: &T) -> Vec<u8> {
        postcard::to_allocvec(form).expect("plain data")
    }

    /// Other packs read these answers by the form from before the host: where a call ran stands after those very bytes.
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
                prop_assert_eq!(read_whole(whole), Some(before.clone()));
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
                prop_assert_eq!(read_whole(no_answer).is_some(), is_old);
            }
        }
    }
}
