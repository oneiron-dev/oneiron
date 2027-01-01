// PORTED FROM crates/oneiron-llm/src/openai_compat/responses.rs @ fc850abbb26
//! The Responses codec and the chain's plan. PORT of `crates/oneiron-llm/src/openai_compat/responses.rs` (349) and
//! `openai_compat/responses/` (`chain.rs` 85, `output.rs` 136, `stream.rs` 282, `turn.rs` 201). The digest of an
//! item is the core's fingerprint, not the standard hasher (one place instead of many: a1). Not carried: the held
//! socket and its poll loop (`OpenAiResponsesLlmStream`), which are the broker's; the stream reader stands on the one
//! stream assembly the four stream codecs share (`wire_common::Assembly`).

use crate::capabilities::admit;
use crate::chat::{self, ChatOptions};
use crate::wire_common;
use crate::forms::{
    ChainRow, Failure, FailureClass, Finish, ImageContent, InputUsage, Message, ModelLimits, OutputUsage, Part,
    ReasoningKind, ResponseFormat, Role, SlotRequest, Served, StreamEvent, Terminal, ToolSpec, Usage, WireReply,
    WireRequest, WireResult,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The path after the route's base path.
pub const PATH: &str = "/responses";
/// The provider's code for an earlier answer it no longer knows (old `RESPONSES_PREVIOUS_NOT_FOUND`).
pub const PREVIOUS_NOT_FOUND: &str = "previous_response_not_found";
/// The provider's code for too many sockets (old `RESPONSES_SOCKET_LIMIT`).
pub const SOCKET_LIMIT: &str = "websocket_connection_limit_reached";
/// The purpose of an item's digest in a chain.
pub const ITEM_DIGEST: Purpose = Purpose::new("model_wire.responses_item");
/// What a request includes to get each reasoning item's encrypted content.
const ENCRYPTED_REASONING_INCLUDE: &str = "reasoning.encrypted_content";
/// How a reasoning part this codec read carries its item, in the part's signature: this prefix, then the model that
/// answered, the item's id and its encrypted content, a line each. Another provider's signature never starts with it.
const ENCRYPTED_REASONING: &str = "openai-reasoning\n";
/// Old `REASONING_BUDGET_PARAM` of `oneiron-model/src/llm/catalog.rs`.
const REASONING_BUDGET_PARAM: &str = "reasoning_budget_tokens";
/// Old `LLAMA_ALIAS_PREFIX` of `oneiron-model/src/llm/backend_identity.rs`.
const LLAMA_ALIAS_PREFIX: &str = "oneiron-llama/";

/// One turn: the request and the input items it carries (old `OpenAiResponsesTurn`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResponsesTurn {
    pub request: WireRequest,
    /// Every input item of the whole conversation, in order.
    pub items: Vec<Value>,
    /// True when the turn names an earlier answer (`previous_response_id`) and carries only the new items.
    pub chained: bool,
    /// The provider keeps the answer (`store`).
    pub stored: bool,
}

impl ResponsesTurn {
    /// Encode one `response.create` event. A full replay sends even the items covered by
    /// the previous response, without naming that response.
    pub fn socket_create(&self, full: bool) -> WireResult<Vec<u8>> {
        use serde_json::value::{RawValue, to_raw_value};

        // build_turn already fixed store, previous_response_id and input. Borrow the checked
        // fields verbatim so a continuation need not rebuild any items.
        let invalid = |_| Failure::of(FailureClass::InvalidRequest);
        let mut event: BTreeMap<String, &RawValue> =
            serde_json::from_slice(&self.request.body).map_err(invalid)?;
        for key in [
            "stream",
            "stream_options",
            "background",
            "conversation",
            "generate",
            "response",
        ] {
            event.remove(key);
        }
        let kind = to_raw_value("response.create").map_err(invalid)?;
        event.insert("type".into(), &kind);
        let input;
        if full && self.chained {
            event.remove("previous_response_id");
            input = to_raw_value(&self.items).map_err(invalid)?;
            event.insert("input".into(), &input);
        }
        serde_json::to_vec(&event).map_err(invalid)
    }
}

/// Where a chain stands in memory while one call is served (old `OpenAiResponsesChain`): the earlier answer's id
/// and the digests of the items it covered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResponsesChain {
    pub(crate) response_id: Option<String>,
    pub(crate) digests: Vec<Id>,
}

impl ResponsesChain {
    /// Old `plan`: the earlier answer's id and the items still to send, or none and every item.
    pub fn plan<'t>(&self, items: &'t [Value]) -> (Option<&str>, &'t [Value]) {
        match &self.response_id {
            Some(id) if self.extended_by(items) => (Some(id.as_str()), &items[self.digests.len()..]),
            _ => (None, items),
        }
    }
    /// Old `extended_by`: this chain plus at least one new item.
    pub fn extended_by(&self, items: &[Value]) -> bool {
        self.response_id.is_some()
            && items.len() > self.digests.len()
            && items.iter().zip(&self.digests).all(|(item, digest)| item_digest(item) == *digest)
    }
    /// Old `record`: the turn that sent `items` and completed as `response`. A response this codec cannot read
    /// leaves the chain empty, so the next turn sends everything.
    pub fn record(&mut self, items: &[Value], response: &Value) {
        let id = response.get("id").and_then(Value::as_str);
        match (id, parse_output(response)) {
            (Some(id), Ok((parts, _))) => {
                self.response_id = Some(id.to_owned());
                let answer = Message { role: Role::Assistant, parts };
                self.digests = items.iter().chain(&items_of(&answer)).map(item_digest).collect();
            }
            _ => self.clear(),
        }
    }
    /// Old `clear`.
    pub fn clear(&mut self) {
        self.response_id = None;
        self.digests.clear();
    }
    /// Old `response_id`.
    pub fn response_id(&self) -> Option<&str> {
        self.response_id.as_deref()
    }
    /// Old `resumed`: a chain from the stored row's id over these items.
    pub fn resumed(items: &[Value], row: &ChainRow) -> ResponsesChain {
        ResponsesChain { response_id: Some(row.provider_answer_id.clone()), digests: item_digests(items) }
    }
}

fn item_digest(item: &Value) -> Id {
    Id::of(ITEM_DIGEST, &[item.to_string().as_bytes()])
}

/// Old `responses_item_digests`, through the fingerprint.
pub fn item_digests(items: &[Value]) -> Vec<Id> {
    items.iter().map(item_digest).collect()
}

/// Old `responses_can_carry`: audio input has no Responses item this codec builds, so it takes the chat path.
pub fn can_carry(request: &SlotRequest) -> bool {
    !request.messages.iter().flat_map(|message| &message.parts).any(|part| matches!(part, Part::Audio { .. }))
}

fn json_text(text: &str) -> WireResult<Value> {
    serde_json::from_str(text).map_err(|_| Failure::of(FailureClass::InvalidRequest))
}

fn tool(tool: &ToolSpec) -> WireResult<Value> {
    Ok(json!({ "type": "function", "name": tool.name, "description": tool.description, "parameters": json_text(&tool.input_schema)? }))
}

/// Old `build_openai_responses_turn`. `store` is the Setting `wire_responses.store_at_provider`.
// NAMES[model-routing]: the port's request names no seat and its limits no summary ability, so these old rules have
// no input yet: the effort pin of a seat, the solo field, the default `reasoning.summary` of a model that
// summarises. The encrypted reasoning is asked only of a model whose limits say it reasons, as the old code did.
pub fn build_turn(request: &SlotRequest, limits: &ModelLimits, chain: &ResponsesChain, store: bool, stream: bool) -> WireResult<ResponsesTurn> {
    if !can_carry(request) {
        return Err(Failure::of(FailureClass::InvalidRequest));
    }
    let options = ChatOptions::from_request(request)?;
    let format = match &request.schema {
        Some(schema) => ResponseFormat::JsonSchema { name: "oneiron_response".into(), schema: schema.clone() },
        None => ResponseFormat::Text,
    };
    admit(request, limits, &format, options.requires_reasoning(), stream, chat::audio_format)?;

    let mut head = Map::new();
    for (key, value) in &request.params {
        head.insert(key.clone(), json_text(value)?);
    }
    // The chat names of the output cap are one Responses field.
    crate::wire_common::apply_output_cap_with_options(
        &mut head,
        options.to_wire_fields(),
        "max_output_tokens",
        limits,
        None,
    );
    let mut reasoning = match head.remove("reasoning") {
        Some(Value::Object(options)) => options,
        Some(_) => return Err(Failure::of(FailureClass::InvalidRequest)),
        None => Map::new(),
    };
    // Chat's flat effort is `reasoning.effort` here.
    if let Some(effort) = head.remove("reasoning_effort") {
        reasoning.insert("effort".into(), effort);
    }
    for key in ["thinking", "output_config", "chat_template_kwargs", REASONING_BUDGET_PARAM] {
        head.remove(key);
    }
    if !reasoning.is_empty() {
        head.insert("reasoning".into(), Value::Object(reasoning));
    }
    let wire_model = request.model.as_str();
    head.insert("model".to_owned(), Value::String(wire_model.to_owned()));
    // The chain lives with the call alone; the vault keeps the transcript. `store` is the owner's Setting (OF-602).
    head.insert("store".into(), Value::Bool(store));
    // A reasoning model's items come back with their encrypted content, so a whole replay sends the model its own
    // earlier reasoning with nothing stored.
    if limits.reasoning {
        let include = head.entry("include").or_insert_with(|| json!([]));
        if let Some(list) = include.as_array_mut()
            && !list.iter().any(|value| value == ENCRYPTED_REASONING_INCLUDE)
        {
            list.push(json!(ENCRYPTED_REASONING_INCLUDE));
        }
    }
    for key in ["stream", "stream_options", "background", "input", "previous_response_id"] {
        head.remove(key);
    }
    if !request.tools.is_empty() {
        head.insert("tools".to_owned(), Value::Array(request.tools.iter().map(tool).collect::<WireResult<_>>()?));
    }
    if let Some(schema) = &request.schema {
        head.insert("text".to_owned(), json!({ "format": { "type": "json_schema", "name": "oneiron_response", "schema": json_text(schema)? } }));
    }
    let items = input_items(request);
    let (previous, input) = chain.plan(&items);
    if stream {
        head.insert("stream".into(), Value::Bool(true));
    }
    if let Some(id) = previous {
        head.insert("previous_response_id".into(), id.into());
    }
    head.insert("input".into(), Value::Array(input.to_vec()));
    let chained = previous.is_some();
    let body = serde_json::to_vec(&Value::Object(head))
        .map_err(|_| Failure::of(FailureClass::InvalidRequest))?;
    let request = WireRequest {
        method: "POST".into(),
        path: PATH.into(),
        query: Vec::new(),
        headers: vec![("content-type".into(), "application/json".into())],
        body,
    };
    Ok(ResponsesTurn { request, items, chained, stored: store })
}

pub(crate) fn input_items(request: &SlotRequest) -> Vec<Value> {
    request
        .messages
        .iter()
        .flat_map(|message| responses_items(message, Some(&request.model)))
        .collect()
}

/// Old `openai_responses_items`: one message as input items. A reasoning part this codec read with its encrypted
/// content goes back as its reasoning item; any other is left out.
pub fn items_of(message: &Message) -> Vec<Value> {
    responses_items(message, None)
}

/// A reasoning item `model` returned, as its part's signature: its id and encrypted content.
fn reasoning_signature(item: &Value, model: Option<&str>) -> Option<String> {
    let model = model.unwrap_or_default();
    let id = item.get("id")?.as_str()?;
    let encrypted = item.get("encrypted_content")?.as_str()?;
    Some(format!("{ENCRYPTED_REASONING}{model}\n{id}\n{encrypted}"))
}

/// The reasoning item a part's signature carries, as `(model, id, encrypted content)`.
fn encrypted_reasoning(signature: &str) -> Option<(&str, &str, &str)> {
    let mut lines = signature.strip_prefix(ENCRYPTED_REASONING)?.splitn(3, '\n');
    Some((lines.next()?, lines.next()?, lines.next()?))
}

/// Old `parse_llama_alias`: exactly the prefix, 32 lowercase hex digits, `/`, 64 lowercase hex digits.
fn is_llama_alias(value: &str) -> bool {
    let hex = |text: &str, len: usize| text.len() == len && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    value.strip_prefix(LLAMA_ALIAS_PREFIX).and_then(|rest| rest.split_once('/')).is_some_and(|(epoch, manifest)| hex(epoch, 32) && hex(manifest, 64))
}

/// Old `same_model`: reasoning `answered` returned goes back to `wire` when it is the same model or `wire`'s dated
/// snapshot (`gpt-5` and `gpt-5-2025-08-07`). A house llama.cpp launch alias stands for `wire` (FIX 7895, 8292).
fn same_model(answered: &str, wire: &str) -> bool {
    let answered = if is_llama_alias(answered) { wire } else { answered };
    answered == wire
        || answered.strip_prefix(wire).and_then(|rest| rest.strip_prefix('-')).is_some_and(|date| {
            date.len() == 10
                && date.bytes().enumerate().all(|(at, byte)| match at {
                    4 | 7 => byte == b'-',
                    _ => byte.is_ascii_digit(),
                })
        })
}

/// JSON text as the old `Value::to_string` wrote it; text that is no JSON as a JSON string.
fn json_again(text: &str) -> String {
    serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_owned())).to_string()
}

/// Old `responses_items` for a request to `wire`: a reasoning item another model returned stays out.
fn responses_items(message: &Message, wire: Option<&str>) -> Vec<Value> {
    let mut items = Vec::new();
    let mut content = Vec::new();
    let text_type = if message.role == Role::Assistant { "output_text" } else { "input_text" };
    let role = match message.role {
        Role::System => "system",
        Role::User | Role::Tool => "user",
        Role::Assistant => "assistant",
    };
    let flush = |content: &mut Vec<Value>, items: &mut Vec<Value>| {
        if !content.is_empty() {
            items.push(json!({ "type": "message", "role": role, "content": std::mem::take(content) }));
        }
    };
    for part in &message.parts {
        match part {
            Part::Text { text, .. } => content.push(json!({ "type": text_type, "text": text })),
            // Its summary stays out: the encrypted content is the reasoning, and a streamed summary's text is joined
            // differently from a whole one's, which would break the chain.
            Part::Reasoning { signature, kind: ReasoningKind::Full | ReasoningKind::Encrypted, .. } => {
                if let Some((_, id, encrypted)) = signature
                    .as_deref()
                    .and_then(encrypted_reasoning)
                    .filter(|(answered, ..)| wire.is_none_or(|wire| same_model(answered, wire)))
                {
                    flush(&mut content, &mut items);
                    items.push(json!({ "type": "reasoning", "id": id, "encrypted_content": encrypted, "summary": [] }));
                }
            }
            Part::Reasoning { kind: ReasoningKind::Summary | ReasoningKind::Count, .. } => {}
            Part::Audio { .. } | Part::Vector { .. } | Part::Score { .. } | Part::ImageMask { .. } => {}
            Part::Image { media_type, image } => {
                let url = match image {
                    ImageContent::Base64 { data } => format!("data:{media_type};base64,{data}"),
                    ImageContent::Url { url } => url.clone(),
                };
                content.push(json!({ "type": "input_image", "image_url": url }));
            }
            Part::ToolCall { call_id, name, input, .. } => {
                flush(&mut content, &mut items);
                items.push(json!({ "type": "function_call", "call_id": call_id, "name": name, "arguments": json_again(input) }));
            }
            Part::ToolResult { call_id, output, .. } => {
                if message.role == Role::Tool {
                    flush(&mut content, &mut items);
                    items.push(json!({ "type": "function_call_output", "call_id": call_id, "output": json_again(output) }));
                } else {
                    content.push(json!({ "type": text_type, "text": json_again(output) }));
                }
            }
        }
    }
    flush(&mut content, &mut items);
    items
}

/// Old `output.rs` `responses_event_type`.
pub fn event_type(event: &Value) -> &str {
    event.get("type").and_then(Value::as_str).unwrap_or("")
}

/// Old `responses_error_code`: the `error.code` of an `error` event.
pub fn error_code(event: &Value) -> Option<&str> {
    (event_type(event) == "error").then(|| event.get("error")?.get("code")?.as_str()).flatten()
}

fn reasoning_part_texts<'a>(item: &'a Value, key: &str) -> Vec<&'a str> {
    item.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(|part| part.get("text")?.as_str()).collect()
}

fn parse_function_call(item: &Value) -> Option<Part> {
    let call_id = item.get("call_id")?.as_str()?.to_owned();
    let name = item.get("name")?.as_str()?.to_owned();
    let arguments = item.get("arguments").and_then(Value::as_str).unwrap_or("{}");
    Some(Part::ToolCall { call_id, name, input: json_again(arguments), signature: None })
}

/// Old `responses_finish_reason`: a response asking for a tool is no finished answer; otherwise its status and
/// incomplete reason name the finish.
fn finish_of(response: &Value, tool_called: bool) -> Finish {
    if tool_called {
        return Finish::ToolCalls;
    }
    match response.get("status").and_then(Value::as_str) {
        Some("completed") => Finish::Stop,
        Some("incomplete") => match response.get("incomplete_details").and_then(|details| details.get("reason")).and_then(Value::as_str) {
            Some("max_output_tokens") => Finish::Length,
            Some("content_filter") => Finish::ContentFiltered,
            Some(other) => Finish::of_provider(other),
            None => Finish::Length,
        },
        Some(other) => Finish::of_provider(other),
        None => Finish::Other { name: "unreported".to_owned() },
    }
}

fn echoed_model(response: &Value) -> Option<&str> {
    response
        .get("model")?
        .as_str()
        .filter(|name| !name.is_empty())
}

// A provider reporting zero tokens is different from one reporting no usage.
fn usage_of(response: &Value) -> Option<Usage> {
    response
        .get("usage")
        .filter(|usage| !usage.is_null())
        .map(parse_usage)
}

/// Old `parse_responses_usage`.
fn parse_usage(usage: &Value) -> Usage {
    let field = |value: &Value, key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    let input = field(usage, "input_tokens");
    let output = field(usage, "output_tokens");
    let cached = usage.get("input_tokens_details").map_or(0, |details| field(details, "cached_tokens"));
    let reasoning = usage.get("output_tokens_details").map_or(0, |details| field(details, "reasoning_tokens"));
    Usage {
        input: InputUsage { total: input, cache_read: cached, cache_write: 0 },
        output: OutputUsage { total: output, text: output.saturating_sub(reasoning), reasoning },
    }
}

/// Old `parse_openai_responses_output`: a finished response object as one reply, its output items in order.
pub fn parse_output(response: &Value) -> WireResult<Served> {
    let output = response
        .get("output")
        .and_then(Value::as_array)
        .ok_or(Failure::of(FailureClass::Empty))?;
    let model = echoed_model(response);
    let mut parts = Vec::new();
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                for part in item.get("content").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(text) = part.get("text").or_else(|| part.get("refusal")).and_then(Value::as_str)
                        && !text.is_empty()
                    {
                        parts.push(Part::Text { text: text.to_owned(), signature: None });
                    }
                }
            }
            Some("reasoning") => {
                for text in reasoning_part_texts(item, "summary") {
                    if !text.is_empty() {
                        parts.push(Part::Reasoning { text: text.to_owned(), signature: None, kind: ReasoningKind::Summary, data: None });
                    }
                }
                let mut signature = reasoning_signature(item, model);
                for (index, text) in reasoning_part_texts(item, "content").into_iter().enumerate() {
                    if !text.is_empty() {
                        let signature = if index == 0 { signature.take() } else { None };
                        parts.push(Part::Reasoning { text: text.to_owned(), signature, kind: ReasoningKind::Full, data: None });
                    }
                }
                // With no text in part zero, the stream first opens its signature-bearing part when the item ends.
                if signature.is_some() {
                    parts.push(Part::Reasoning { text: String::new(), signature, kind: ReasoningKind::Full, data: None });
                }
            }
            Some("function_call") => parts.push(
                parse_function_call(item).ok_or(Failure::of(FailureClass::InvalidRequest))?,
            ),
            // A built-in tool this codec never offers could stand behind the text: the read fails rather than read
            // tool-free.
            Some(other) if other.ends_with("_call") => {
                return Err(Failure::of(FailureClass::InvalidRequest));
            }
            _ => {}
        }
    }
    let tool_called = parts.iter().any(|part| matches!(part, Part::ToolCall { .. }));
    let finish = finish_of(response, tool_called);
    if parts.is_empty() {
        return Err(Failure::of(if finish == Finish::ContentFiltered {
            FailureClass::ContentFiltered
        } else {
            FailureClass::Empty
        }));
    }
    let usage = usage_of(response);
    let model_answered = model.map(str::to_owned);
    Ok((parts, Terminal { finish, usage, model_answered, partial: None }))
}

/// Old `ToolHeader`: a function call's id and name, and whether its arguments came as deltas.
#[derive(Clone, Debug, Default)]
struct ToolHeader {
    call_id: String,
    name: String,
    streamed: bool,
}

/// Old `responses/stream.rs` `OpenAiResponsesStreamAccumulator`: the socket's events as stream events, with text,
/// reasoning and tool parts keyed by output item, on the crate's one stream assembly (`wire_common::Assembly`).
#[derive(Clone, Debug, Default)]
pub struct ResponsesStream {
    assembly: wire_common::Assembly,
    tools: BTreeMap<u64, ToolHeader>,
    tool_called: bool,
    /// The last model announced before the terminal response.
    model: Option<String>,
}

/// Old `responses_error`: an `error` event or a failed response as the failure its status would be.
fn stream_failure(event: &Value) -> Failure {
    let body = if event_type(event) == "response.failed" {
        json!({ "error": event.get("response").and_then(|response| response.get("error")).cloned().unwrap_or(Value::Null) })
    } else {
        event.clone()
    };
    let named = event.get("status").and_then(Value::as_u64).and_then(|status| u16::try_from(status).ok()).filter(|status| (400..=599).contains(status));
    let status = named.unwrap_or_else(|| wire_common::stream_error_status(&body));
    chat::classify_status(WireReply { status, headers: &[], body: &serde_json::to_vec(&body).expect("JSON values encode") })
}

// An encrypted item can close before the provider names the answering model. Its signature
// carries that name in both the part's closing event and the assembled message.
fn update_signature_model(signature: &mut String, model: &str) {
    if let Some((previous, ..)) = encrypted_reasoning(signature)
        && previous != model
    {
        let start = ENCRYPTED_REASONING.len();
        signature.replace_range(start..start + previous.len(), model);
    }
}

fn apply_model_echo(event: &mut StreamEvent, model: &str) {
    match event {
        StreamEvent::ReasoningEnd {
            signature: Some(signature),
            ..
        } => {
            update_signature_model(signature, model);
        }
        StreamEvent::Done { message, terminal } => {
            terminal.model_answered = Some(model.to_owned());
            for part in &mut message.parts {
                if let Part::Reasoning {
                    signature: Some(signature),
                    ..
                } = part
                {
                    update_signature_model(signature, model);
                }
            }
        }
        _ => {}
    }
}

impl ResponsesStream {
    pub fn new() -> ResponsesStream {
        ResponsesStream::default()
    }

    /// Old `push_event`: one event of the turn. Nothing is read after the terminal event.
    pub fn push_event(&mut self, event: &Value) -> WireResult<Vec<StreamEvent>> {
        if self.assembly.is_done() {
            return Ok(Vec::new());
        }
        let at = |key: &str| event.get(key).and_then(Value::as_u64).unwrap_or(0);
        let index = at("output_index");
        let delta = event.get("delta").and_then(Value::as_str).unwrap_or("");
        let kind = event_type(event);
        match kind {
            "response.output_item.added" | "response.output_item.done" => {
                let item = event.get("item").ok_or(Failure::of(FailureClass::InvalidRequest))?;
                match item.get("type").and_then(Value::as_str) {
                    Some("function_call") => {
                        let named = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default();
                        let header = self.tools.entry(index).or_default();
                        if header.call_id.is_empty() {
                            header.call_id = named("call_id").to_owned();
                            header.name = named("name").to_owned();
                        } else if [(named("call_id"), &header.call_id), (named("name"), &header.name)].iter().any(|(said, opened)| !said.is_empty() && said != opened) {
                            // A later item that names another call or tool is not the call that opened: it is
                            // refused, never read under the opened header.
                            return Err(Failure::of(FailureClass::InvalidRequest));
                        }
                        let header = header.clone();
                        self.tool_called = true;
                        let id = format!("tool-{index}");
                        let mut events = self.assembly.tool(&id, &header.call_id, &header.name, "", None)?;
                        // An item whose arguments came whole, with no deltas, carries them on its done event.
                        if kind == "response.output_item.done"
                            && !header.streamed
                            && let Some(arguments) = item.get("arguments").and_then(Value::as_str)
                        {
                            self.tools.entry(index).or_default().streamed = true;
                            events.extend(self.assembly.tool(&id, &header.call_id, &header.name, arguments, None)?);
                        }
                        Ok(events)
                    }
                    // A finished reasoning item carries its encrypted content, which a whole replay sends back.
                    Some("reasoning") if kind == "response.output_item.done" => {
                        match reasoning_signature(item, self.model.as_deref()) {
                            Some(signature) => self.assembly.reasoning(
                                &format!("reasoning-{index}-0"),
                                "",
                                Some(signature),
                                ReasoningKind::Full,
                                None,
                            ),
                            None => Ok(Vec::new()),
                        }
                    }
                    // A built-in tool this codec never offers: the read fails rather than read tool-free.
                    Some(other) if other.ends_with("_call") => {
                        Err(Failure::of(FailureClass::InvalidRequest))
                    }
                    _ => Ok(Vec::new()),
                }
            }
            "response.created" | "response.in_progress" => {
                if let Some(model) = event.get("response").and_then(echoed_model) {
                    self.model = Some(model.to_owned());
                }
                Ok(Vec::new())
            }
            "response.output_text.delta" | "response.refusal.delta" => self.assembly.text(&format!("text-{index}-{}", at("content_index")), delta, None),
            "response.reasoning_summary_text.delta" => self.assembly.reasoning(&format!("reasoning-summary-{index}-{}", at("summary_index")), delta, None, ReasoningKind::Summary, None),
            "response.reasoning_text.delta" => self.assembly.reasoning(&format!("reasoning-{index}-{}", at("content_index")), delta, None, ReasoningKind::Full, None),
            "response.function_call_arguments.delta" => {
                let header = self
                    .tools
                    .get_mut(&index)
                    .ok_or(Failure::of(FailureClass::InvalidRequest))?;
                header.streamed = true;
                self.assembly.tool(&format!("tool-{index}"), &header.call_id, &header.name, delta, None)
            }
            "response.completed" | "response.incomplete" => {
                self.finish(event.get("response").unwrap_or(&Value::Null))
            }
            "response.failed" | "error" => Err(stream_failure(event)),
            _ => Ok(Vec::new()),
        }
    }

    fn finish(&mut self, response: &Value) -> WireResult<Vec<StreamEvent>> {
        let finish = finish_of(response, self.tool_called);
        let mut events = self.assembly.finish(usage_of(response), finish)?;
        if let Some(model) = echoed_model(response).or(self.model.as_deref()) {
            for event in &mut events {
                apply_model_echo(event, model);
            }
        }
        Ok(events)
    }

    /// Old `finish_eof`: a socket that ends before its terminal event cut the turn (old `StreamCut`).
    pub fn finish_eof(&mut self) -> WireResult<Vec<StreamEvent>> {
        if self.assembly.is_done() { Ok(Vec::new()) } else { Err(Failure { detail: "stream cut".into(), ..Failure::of(FailureClass::CutAfterSend) }) }
    }

    /// Old `abort_with_usage`.
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        self.assembly.abort(usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pushed(stream: &mut ResponsesStream, events: &[Value]) -> Vec<StreamEvent> {
        events.iter().flat_map(|event| stream.push_event(event).expect("a readable event")).collect()
    }

    #[test]
    fn a_stream_gathers_text_and_a_tool_whose_arguments_came_whole_and_ends_as_a_tool_call() {
        let mut stream = ResponsesStream::new();
        let events = pushed(
            &mut stream,
            &[
                json!({ "type": "response.created", "response": { "model": "stand-in-model" } }),
                json!({ "type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": "he" }),
                json!({ "type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": "llo" }),
                json!({ "type": "response.output_item.added", "output_index": 1, "item": { "type": "function_call", "call_id": "call-1", "name": "look" } }),
                json!({ "type": "response.output_item.done", "output_index": 1, "item": { "type": "function_call", "call_id": "call-1", "name": "look", "arguments": "{\"q\":1}" } }),
                json!({ "type": "response.completed", "response": { "status": "completed", "usage": { "input_tokens": 3, "output_tokens": 2 } } }),
            ],
        );
        let Some(StreamEvent::Done { message, terminal }) = events.last() else { panic!("the turn ends in one Done: {events:?}") };
        assert_eq!(
            message.parts,
            vec![Part::Text { text: "hello".into(), signature: None }, Part::ToolCall { call_id: "call-1".into(), name: "look".into(), input: "{\"q\":1}".into(), signature: None }]
        );
        assert_eq!(terminal.finish, Finish::ToolCalls, "a response asking for a tool is no finished answer");
        assert_eq!(terminal.usage.map(|usage| (usage.input.total, usage.output.total)), Some((3, 2)));
        assert!(stream.push_event(&json!({ "type": "response.output_text.delta", "delta": "late" })).unwrap().is_empty(), "nothing is read after the terminal event");
        assert!(stream.finish_eof().unwrap().is_empty());
    }

    #[test]
    fn a_stream_with_no_terminal_event_reads_as_the_class_cut_after_send_and_a_failed_response_by_its_status() {
        let mut stream = ResponsesStream::new();
        pushed(&mut stream, &[json!({ "type": "response.output_text.delta", "delta": "half" })]);
        assert_eq!(stream.finish_eof().unwrap_err().class, FailureClass::CutAfterSend);
        let mut stream = ResponsesStream::new();
        let failed = json!({ "type": "response.failed", "response": { "error": { "type": "rate_limit_error", "message": "slow down" } } });
        assert_eq!(stream.push_event(&failed).unwrap_err().class, FailureClass::RateLimited);
        let mut stream = ResponsesStream::new();
        assert_eq!(stream.push_event(&json!({ "type": "error", "status": 401, "error": { "code": "bad_key" } })).unwrap_err().class, FailureClass::Auth);
        // A built-in tool this codec never offers, and arguments for a call never announced, fail the read.
        let mut stream = ResponsesStream::new();
        assert!(stream.push_event(&json!({ "type": "response.output_item.added", "item": { "type": "web_search_call" } })).is_err());
        assert!(stream.push_event(&json!({ "type": "response.function_call_arguments.delta", "output_index": 4, "delta": "{" })).is_err());
    }

    fn completed(id: &str, text: &str) -> Value {
        json!({ "id": id, "status": "completed", "model": "gpt-5", "output": [
            { "type": "message", "content": [{ "type": "output_text", "text": text }] }
        ] })
    }

    #[test]
    fn a_chain_sends_only_the_items_past_its_answer_and_everything_when_the_history_differs() {
        let first = vec![json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] })];
        let mut chain = ResponsesChain::default();
        assert_eq!(chain.plan(&first), (None, &first[..]));
        chain.record(&first, &completed("resp_1", "hello"));
        assert_eq!(chain.response_id(), Some("resp_1"));
        let answer = items_of(&Message { role: Role::Assistant, parts: vec![Part::Text { text: "hello".into(), signature: None }] });
        let mut next = first.clone();
        next.extend(answer);
        next.push(json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "again" }] }));
        let (previous, input) = chain.plan(&next);
        assert_eq!((previous, input.len()), (Some("resp_1"), 1));
        // The same items, not one more: no chain.
        assert_eq!(chain.plan(&next[..2]).0, None);
        // A changed earlier item: every item again.
        let mut changed = next.clone();
        changed[0] = json!({ "type": "message", "role": "user", "content": [] });
        assert_eq!(chain.plan(&changed), (None, &changed[..]));
        // An answer this codec cannot read leaves the chain empty.
        chain.record(&next, &json!({ "id": "resp_2" }));
        assert_eq!(chain.response_id(), None);
        let resumed = ResponsesChain::resumed(&first, &ChainRow { provider_answer_id: "resp_9".into(), answered_at: Default::default() });
        assert!(resumed.extended_by(&next));
    }

    #[test]
    fn reasoning_goes_back_only_to_the_same_model_its_dated_snapshot_or_a_launch_alias_fix_7895_8292() {
        use crate::forms::CallKind;
        use crate::tests::codec_request;
        let alias = format!("oneiron-llama/{}/{}", "a".repeat(32), "0".repeat(64));
        for (origin, model, kept) in [
            ("gpt-5", "gpt-5", true),
            ("gpt-5-2025-08-07", "gpt-5", true),
            ("gpt-5-mini", "gpt-5", false),
            ("gpt-5-2025-8-07x", "gpt-5", false),
            ("gpt-5", "o3", false),
            (&alias, "qwen-local", true),
            (&format!("{alias}/"), "qwen-local", false),
        ] {
            let signature = format!("openai-reasoning\n{origin}\nrs_1\nsecret-blob");
            let part = Part::Reasoning {
                text: String::new(), signature: Some(signature), kind: ReasoningKind::Full, data: None,
            };
            let message = Message { role: Role::Assistant, parts: vec![part] };
            assert_eq!(items_of(&message)[0]["encrypted_content"], "secret-blob");
            let r = codec_request(CallKind::Generate, model, "openai", "openai.responses", vec![message]);
            let sent = build_turn(&r, &r.limits, &ResponsesChain::default(), false, false).unwrap();
            assert_eq!(sent.items.len(), usize::from(kept), "{origin} → {model}");
            let body: Value = serde_json::from_slice(&sent.request.body).unwrap();
            assert_eq!(body["input"], json!(sent.items));
        }
    }

    #[test]
    fn an_answer_reads_in_order_and_an_empty_one_or_an_unoffered_tool_is_refused() {
        let response = json!({ "status": "completed", "model": "gpt-5", "usage": { "input_tokens": 10, "output_tokens": 7,
            "input_tokens_details": { "cached_tokens": 4 }, "output_tokens_details": { "reasoning_tokens": 5 } },
            "output": [
                { "type": "reasoning", "id": "rs_1", "encrypted_content": "blob", "summary": [{ "text": "thought" }] },
                { "type": "function_call", "call_id": "c1", "name": "look", "arguments": "{\"q\": 1}" }
            ] });
        let (parts, terminal) = parse_output(&response).unwrap();
        assert_eq!(parts.len(), 3);
        assert!(matches!(&parts[1], Part::Reasoning { signature: Some(s), .. } if s.ends_with("gpt-5\nrs_1\nblob")));
        assert!(matches!(&parts[2], Part::ToolCall { input, .. } if input == "{\"q\":1}"));
        assert_eq!(terminal.finish, Finish::ToolCalls);
        assert_eq!(terminal.usage.unwrap().output.text, 2);
        assert_eq!(parse_output(&json!({ "status": "completed", "output": [] })).unwrap_err().class, FailureClass::Empty);
        let filtered = json!({ "status": "incomplete", "incomplete_details": { "reason": "content_filter" }, "output": [] });
        assert_eq!(parse_output(&filtered).unwrap_err().class, FailureClass::ContentFiltered);
        let builtin = json!({ "status": "completed", "output": [{ "type": "web_search_call" }] });
        assert_eq!(parse_output(&builtin).unwrap_err().class, FailureClass::InvalidRequest);
        let reply = json!({ "status":"incomplete", "output":[{"type":"message","content":[{"text":"hi"}]}] });
        assert_eq!(parse_output(&reply).unwrap().1.finish, Finish::Length);
    }

    #[test]
    fn an_error_event_names_its_code() {
        let event = json!({ "type": "error", "error": { "code": PREVIOUS_NOT_FOUND } });
        assert_eq!(error_code(&event), Some(PREVIOUS_NOT_FOUND));
        assert_eq!(error_code(&json!({ "type": "response.failed", "error": { "code": "x" } })), None);
    }

    /// Old Responses stream: the identity of a function call is the one its item opened with. A done item that
    /// names another call id or another tool is refused; it is never read under the header that opened. A done
    /// item that names neither is the open call's.
    #[test]
    fn a_done_item_that_names_another_call_or_tool_than_the_one_that_opened_is_refused() {
        let added = json!({ "type": "response.output_item.added", "output_index": 0, "item": { "type": "function_call", "call_id": "call-1", "name": "look" } });
        let done = |item: Value| json!({ "type": "response.output_item.done", "output_index": 0, "item": item });
        for item in [json!({ "type": "function_call", "call_id": "call-2", "name": "look", "arguments": "{}" }), json!({ "type": "function_call", "call_id": "call-1", "name": "erase", "arguments": "{}" })] {
            let mut stream = ResponsesStream::new();
            stream.push_event(&added).expect("the item opens");
            assert_eq!(stream.push_event(&done(item.clone())).expect_err("another identity").class, FailureClass::InvalidRequest, "{item}");
        }
        let mut stream = ResponsesStream::new();
        stream.push_event(&added).expect("the item opens");
        assert!(stream.push_event(&done(json!({ "type": "function_call", "arguments": "{}" }))).is_ok(), "no identity named: the open call's");
    }
}
