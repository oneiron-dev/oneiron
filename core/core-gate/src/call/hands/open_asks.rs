use super::*;
use core_base::fingerprint::Id;
use core_rows::scope::Moment;
use serde::de;
use std::fmt;
use std::marker::PhantomData;

/// Read only the held act the indexed ask names. A missing one leaves an ordinary
/// ask visible without its details. A hand-over never consults the held table.
pub(super) fn open_ask(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    open: core_checkin::OpenAsk,
    owner: bool,
    direct: bool,
) -> Option<part_b::checkin::OpenAskSeen> {
    if open.handover {
        return handover::seen(read, judged, open);
    }
    let (row, _) = core_checkin::read_ask(&read.snapshot, open.id).ok()?;
    if row.is_power_ask() {
        return opening::seen(gate, read, judged, &row, open, direct);
    }
    let id = crate::types::HeldId(open.held_act);
    let mut ask = part_b::checkin::OpenAskSeen::from(open);
    if let Some((key, row)) = crate::budget::review_of(&read.snapshot, ask.ask).ok()? {
        ask.verb = Some(crate::budget::EVENT);
        ask.place = Some(row.act.place);
        ask.named.push(part_b::checkin::NamedRowShown {
            key,
            shown: None,
            through: None,
        });
        return owner.then_some(ask);
    }
    if crate::meter::is_quote_hold(&read.snapshot, &id) {
        if !owner || !direct {
            return None;
        }
        let (held, _) = super::read_held(&read.snapshot, &id)?;
        if held.ask != ask.ask {
            return None;
        }
        let quote = crate::meter::quote_preview(read, &held, &row)?;
        show_held(read, &mut ask, &held);
        ask.quote = Some(quote);
        return Some(ask);
    }
    if let Some((held, _)) = super::read_held(&read.snapshot, &id)
        && held.ask == ask.ask
    {
        show_held(read, &mut ask, &held);
    } else if let Some(intent) = crate::effect::rows::intent_for_ask(&read.snapshot, ask.ask, id.0)
    {
        show_intent(&mut ask, &intent);
    }
    Some(ask)
}

const TARGET_PROVIDER: Name = Name::new("checkin.target.provider");
const TARGET_ROUTE: Name = Name::new("checkin.target.route");
const TARGET_MODEL: Name = Name::new("checkin.target.model");

fn push_named_unique(ask: &mut part_b::checkin::OpenAskSeen, key: RowKey, shown: Option<Id>) {
    if !ask.named.iter().any(|n| n.key == key) {
        ask.named.push(part_b::checkin::NamedRowShown {
            key,
            shown,
            through: None,
        });
    }
}

fn show_target(ask: &mut part_b::checkin::OpenAskSeen, kind: Name, name: String) {
    if !name.is_empty() {
        push_named_unique(ask, RowKey::new(kind, name.into_bytes()), None);
    }
}

pub(super) fn show_held(
    read: &ReadState,
    ask: &mut part_b::checkin::OpenAskSeen,
    held: &super::HeldAct,
) {
    use part_b::checkin::NamedRowShown;

    ask.verb = Some(held.verb.clone());
    ask.place = Some(held.place);
    // Need ADEF-NEW-6: a held admission inside a person's act shows what its yes admits.
    if held.verb == core_pack_api::ADMIT_AGENT_OF_ACT {
        ask.admits = part_b::args(&held.verb, &held.input).ok();
    }
    let origin = &held.origin;
    ask.named.extend(
        origin
            .named_rows()
            .iter()
            .map(|(key, shown)| NamedRowShown {
                key: key.clone(),
                shown: *shown,
                through: None,
            }),
    );
    // A row of the called pack's nameable kind shows its key and that pack only (need MR-11).
    if let Some((pack, rows)) = origin.callee_rows() {
        ask.named.extend(rows.iter().map(|(key, _)| NamedRowShown {
            key: key.clone(),
            shown: None,
            through: Some(pack.clone()),
        }));
    }
    if let Some((key, shown)) = origin.run_bound().and_then(|b| b.subject.as_ref()) {
        push_named_unique(ask, key.clone(), *shown);
    }
    // What a held core write names, read from its frozen input: the pack and its pin, the key and its value, the Grant.
    if read
        .verbs
        .get(&held.verb)
        .is_some_and(|row| row.owner == core_pack::CORE)
    {
        let operands =
            crate::core_body::held_operands::held_operands(read, &held.verb, &held.input);
        for (what, text) in operands.into_iter().flatten() {
            push_named_unique(ask, RowKey::new(what, text.into_bytes()), None);
        }
    }
    // Non-secret egress target metadata for policy holds and model.slot / wire_*.serve calls.
    if let Some(target) = crate::call::held::read_policy_hold_target(&read.snapshot, held) {
        if let Some(provider) = target.provider {
            show_target(ask, TARGET_PROVIDER, provider);
        }
        if let Some(route) = target.route {
            show_target(ask, TARGET_ROUTE, route);
        }
    }
    let is_model_slot_serve = held
        .origin
        .fills_port_operation()
        .is_some_and(|(port, op)| {
            *port == crate::tables::ports::MODEL_SLOT
                && (op.as_str() == "serve" || op.as_str().ends_with(".serve"))
        });
    let is_wire_serve =
        held.verb.as_str().starts_with("wire_") && held.verb.as_str().ends_with(".serve");
    if (is_model_slot_serve || is_wire_serve)
        && let Some(target) = decode_slot_target(&held.input)
    {
        show_target(ask, TARGET_PROVIDER, target.provider);
        show_target(ask, TARGET_MODEL, target.model);
        if let Some(route) = target.route_name {
            show_target(ask, TARGET_ROUTE, route);
        }
    }
}

fn show_intent(ask: &mut part_b::checkin::OpenAskSeen, intent: &crate::effect::rows::IntentRow) {
    ask.verb = Some(intent.verb.clone());
    ask.place = Some(intent.place);
    let named_frame = core_pack_api::outside::duplex::Frame::read(&intent.request)
        .map(|duplex| duplex.named)
        .or_else(|_| core_pack_api::outside::named::Frame::read(&intent.request));
    if let Ok(frame) = named_frame {
        show_target(ask, frame.key, frame.name);
        show_target(ask, TARGET_MODEL, frame.quote.model);
        show_target(ask, intent.port.clone(), frame.request.host);
    } else if let Some(req) = core_pack_api::RequestFrame::read(&intent.request) {
        show_target(ask, intent.port.clone(), req.host);
    }
    if ask.named.is_empty() {
        let key = RowKey::new(
            intent.port.clone(),
            intent.port.as_str().as_bytes().to_vec(),
        );
        push_named_unique(ask, key, None);
    }
}

struct SlotTarget {
    provider: String,
    model: String,
    route_name: Option<String>,
}

/// Decodes ONLY the non-secret target identifiers (`route.provider`, `model`, optional `route_name`)
/// from a `model.slot.serve` / `wire_*.serve` input (`ActInput` wrapping `SlotRequest` or
/// `SlotRequestOnRoute`), discarding `messages`, `tools`, `params`, `provider_options`, `schema`,
/// `voice`, and `login` without retaining their bytes.
fn decode_slot_target(input: &[u8]) -> Option<SlotTarget> {
    let args = postcard::from_bytes::<core_pack_api::ActInput>(input).map(|frame| frame.args);
    let payload: &[u8] = match &args {
        Ok(bytes) => bytes.as_slice(),
        Err(_) => input,
    };
    let (head, rest) = postcard::take_from_bytes::<SlotRequestHead>(payload).ok()?;
    let route_name = postcard::take_from_bytes::<SlotRequestTail>(rest)
        .ok()
        .and_then(|(_, after_req)| {
            if after_req.is_empty() {
                None
            } else {
                postcard::take_from_bytes::<String>(after_req)
                    .ok()
                    .and_then(|(route, leftover)| leftover.is_empty().then_some(route))
            }
        });
    Some(SlotTarget {
        provider: head.route.provider,
        model: head.model,
        route_name,
    })
}

/// Zero-retention string skipper for postcard decoding (never copies prompt/secret bytes).
struct SkipStr;

impl<'de> Deserialize<'de> for SkipStr {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl de::Visitor<'_> for V {
            type Value = SkipStr;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string")
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(SkipStr)
            }
            fn visit_string<E: de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(SkipStr)
            }
        }
        deserializer.deserialize_str(V)
    }
}

/// Zero-retention sequence skipper for postcard decoding.
struct SkipVec<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for SkipVec<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for V<T> {
            type Value = SkipVec<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a sequence")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<T>()?.is_some() {}
                Ok(SkipVec(PhantomData))
            }
        }
        deserializer.deserialize_seq(V(PhantomData))
    }
}

/// Zero-retention map skipper for postcard decoding.
struct SkipMap<K, V>(PhantomData<(K, V)>);

impl<'de, K: Deserialize<'de>, V: Deserialize<'de>> Deserialize<'de> for SkipMap<K, V> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<K, V>(PhantomData<(K, V)>);
        impl<'de, K: Deserialize<'de>, V: Deserialize<'de>> de::Visitor<'de> for Visitor<K, V> {
            type Value = SkipMap<K, V>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map")
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<K, V>()?.is_some() {}
                Ok(SkipMap(PhantomData))
            }
        }
        deserializer.deserialize_map(Visitor(PhantomData))
    }
}

#[derive(Deserialize)]
enum SlotCallKind {
    Generate,
    Embed,
    Rerank,
    Tag,
    Score,
    Transcribe,
    Speak,
    Image,
}

#[derive(Deserialize)]
struct SkipLoginHandle {
    _login: Id,
    _account: Id,
}

#[derive(Deserialize)]
struct SlotRouteHead {
    provider: String,
    _codec: SkipStr,
    _host: Option<SkipStr>,
    _base_path: SkipStr,
    _login: Option<SkipLoginHandle>,
}

#[derive(Deserialize)]
struct SlotRequestHead {
    _kind: SlotCallKind,
    model: String,
    route: SlotRouteHead,
}

#[derive(Deserialize)]
enum SkipRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Deserialize)]
enum SkipReasoningKind {
    Full,
    Summary,
    Encrypted,
    Count,
}

#[derive(Deserialize)]
enum SkipImageContent {
    Base64 { _data: SkipStr },
    Url { _url: SkipStr },
}

#[derive(Deserialize)]
enum SkipPart {
    Text {
        _text: SkipStr,
        _signature: Option<SkipStr>,
    },
    Reasoning {
        _text: SkipStr,
        _signature: Option<SkipStr>,
        _kind: SkipReasoningKind,
        _data: Option<SkipStr>,
    },
    ToolCall {
        _call_id: SkipStr,
        _name: SkipStr,
        _input: SkipStr,
        _signature: Option<SkipStr>,
    },
    ToolResult {
        _call_id: SkipStr,
        _output: SkipStr,
        _is_error: bool,
    },
    Image {
        _media_type: SkipStr,
        _image: SkipImageContent,
    },
    Audio {
        _media_type: SkipStr,
        _data: SkipStr,
    },
    Vector {
        _values: SkipVec<f32>,
    },
    Score {
        _index: u32,
        _score: f32,
    },
    ImageMask {
        _media_type: SkipStr,
        _image: SkipImageContent,
    },
}

#[derive(Deserialize)]
struct SkipMessage {
    _role: SkipRole,
    _parts: SkipVec<SkipPart>,
}

#[derive(Deserialize)]
struct SkipToolSpec {
    _name: SkipStr,
    _description: SkipStr,
    _input_schema: SkipStr,
}

#[derive(Deserialize)]
struct SkipModelLimits {
    _streaming: bool,
    _tool_calling: bool,
    _tool_results: bool,
    _image_input: bool,
    _audio_input: bool,
    _json_response: bool,
    _reasoning: bool,
    _context_tokens: u64,
    _max_output_tokens: u64,
    _prefill: bool,
    _reasoning_history: bool,
    _provider_max_output_tokens: u64,
}

#[derive(Deserialize)]
struct SlotRequestTail {
    _messages: SkipVec<SkipMessage>,
    _tools: SkipVec<SkipToolSpec>,
    _params: SkipMap<SkipStr, SkipStr>,
    _provider_options: SkipMap<SkipStr, SkipStr>,
    _schema: Option<SkipStr>,
    _deadline: Option<Moment>,
    _limits: SkipModelLimits,
    _voice: Option<SkipStr>,
    _raw_controls: SkipVec<SkipStr>,
}
