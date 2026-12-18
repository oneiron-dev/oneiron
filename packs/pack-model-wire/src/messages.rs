// PORTED FROM crates/oneiron-llm/src/anthropic/wire.rs @ fc850abbb26
//! The Anthropic Messages codec. PORT of `crates/oneiron-llm/src/anthropic/wire.rs` (497), `anthropic/wire/cache.rs`
//! (170), `anthropic/stream.rs` (275, the accumulator; its `Stream` over the transport is not carried) and
//! `anthropic/options.rs` (149), with the cases of `anthropic/tests.rs` (203). Values in, values out: the engine's
//! types become this crate's [`crate::forms`]. The limit reading and the stream assembly every wire shares are in
//! [`crate::chat`].

use crate::capabilities::admit;
use crate::wire_common::{Assembly, apply_output_cap, fail, is_limit_status, limit_failure, response_format, stream_error_status, wire_params};
use crate::forms::{Failure, FailureClass, Finish, ImageContent, InputUsage, Message, ModelLimits, OutputUsage, Part, ReasoningKind, Role, SlotRequest, Served, StreamEvent, Terminal, ToolSpec, Usage, WireReply, WireRequest, WireResult};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The path of a Messages request, after the route's base path (old `anthropic/backend.rs` `endpoint_path`).
pub const PATH: &str = "/messages";
/// The version header the old config sent (`anthropic_version`).
pub const VERSION: &str = "2023-06-01";
/// The host's provider-options namespace and its cache key (old `code_run` `HOST_PROVIDER_OPTIONS`,
/// `CACHE_BOUNDARIES_KEY`): a list of `{"at":"message","message":m,"part":p}` or `{"at":"tool","tool":t}`.
pub const HOST_OPTIONS: &str = "oneiron";
pub const CACHE_BOUNDARIES_KEY: &str = "cache_boundaries";

/// The request's `anthropic` provider options (old `options.rs` `AnthropicProviderOptions`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessagesOptions {
    pub fields: std::collections::BTreeMap<String, Value>,
    pub thinking: Option<ThinkingOptions>,
    pub cache: Option<CacheTier>,
}

/// Old `options.rs` `AnthropicThinkingOptions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThinkingOptions {
    pub budget_tokens: Option<u64>,
}

/// Old `options.rs` `AnthropicCacheTier`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheTier {
    Short,
    Long,
}

impl MessagesOptions {
    /// The namespace of the options in `SlotRequest::provider_options` (old `NAMESPACE`).
    pub const NAMESPACE: &'static str = "anthropic";
    /// Old `from_request` and `from_namespaced_value`: unknown or ill-typed fields are refused.
    ///
    /// The old `thinking` kept any `type`; the signature's [`ThinkingOptions`] holds only the budget, so a thinking
    /// of `type` `enabled` reads into it and any other stays in `fields` as its type and budget (and still requires
    /// reasoning). The cache tier is read here (FIX 6029).
    pub fn from_request(request: &SlotRequest) -> WireResult<MessagesOptions> {
        let Some(text) = request.provider_options.get(Self::NAMESPACE) else { return Ok(MessagesOptions { cache: Some(CacheTier::Short), ..MessagesOptions::default() }) };
        let value: Value = serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, "anthropic options"))?;
        let object = value.as_object().ok_or_else(|| fail(FailureClass::InvalidRequest, "anthropic options"))?;
        let mut options = MessagesOptions::default();
        for (key, value) in object {
            if key == "thinking" {
                let kind = value.get("type").and_then(Value::as_str).ok_or_else(|| fail(FailureClass::InvalidRequest, "thinking"))?;
                let budget = match value.get("budget_tokens") {
                    None | Some(Value::Null) => None,
                    Some(budget) => Some(budget.as_u64().ok_or_else(|| fail(FailureClass::InvalidRequest, "thinking"))?),
                };
                // As the old typed read: other fields are not carried; the type and the budget are.
                if kind == "enabled" {
                    options.thinking = Some(ThinkingOptions { budget_tokens: budget });
                } else {
                    let mut thinking = Map::new();
                    thinking.insert("type".into(), json!(kind));
                    if let Some(budget) = budget {
                        thinking.insert("budget_tokens".into(), json!(budget));
                    }
                    options.fields.insert(key.clone(), Value::Object(thinking));
                }
                continue;
            }
            options.fields.insert(key.clone(), value.clone());
        }
        options.cache = cache_tier(&options.fields);
        Ok(options)
    }
    /// Old `to_wire_fields`.
    pub fn to_wire_fields(&self) -> std::collections::BTreeMap<String, Value> {
        let mut fields = self.fields.clone();
        if let Some(thinking) = &self.thinking {
            let mut object = Map::new();
            object.insert("type".into(), json!("enabled"));
            if let Some(budget) = thinking.budget_tokens {
                object.insert("budget_tokens".into(), json!(budget));
            }
            fields.insert("thinking".into(), Value::Object(object));
        }
        fields
    }
    /// Old `requires_reasoning`.
    pub fn requires_reasoning(&self) -> bool {
        self.thinking.is_some() || self.fields.contains_key("thinking")
    }
}

/// Old `cache_tier` (FIX 6029): the provider's default five minutes unless a `cache_control` the raw options carry
/// asks for one hour; every one counts and tiers that differ take the shortest; `None` for one not known. The walk
/// goes as deep as the JSON reader let the options in (its own ceiling of 128 levels).
fn cache_tier(raw: &BTreeMap<String, Value>) -> Option<CacheTier> {
    let mut asked = Vec::new();
    for (key, value) in raw {
        collect_cache_tiers(key, value, &mut asked);
    }
    let mut tier = None;
    for one in asked {
        let one = one?;
        tier = Some(if tier == Some(CacheTier::Short) || one == CacheTier::Short { CacheTier::Short } else { CacheTier::Long });
    }
    Some(tier.unwrap_or(CacheTier::Short))
}

fn collect_cache_tiers(key: &str, value: &Value, tiers: &mut Vec<Option<CacheTier>>) {
    if key == "cache_control" {
        tiers.push(cache_control_tier(value));
        return;
    }
    match value {
        Value::Object(object) => object.iter().for_each(|(key, inner)| collect_cache_tiers(key, inner, tiers)),
        Value::Array(items) => items.iter().for_each(|item| collect_cache_tiers("", item, tiers)),
        _ => {}
    }
}

fn cache_control_tier(control: &Value) -> Option<CacheTier> {
    if control.get("type").and_then(Value::as_str) != Some("ephemeral") {
        return None;
    }
    match control.get("ttl") {
        None => Some(CacheTier::Short),
        Some(ttl) => match ttl.as_str()? {
            "5m" => Some(CacheTier::Short),
            "1h" => Some(CacheTier::Long),
            _ => None,
        },
    }
}

/// The effort of the request's `reasoning_effort` parameter as this wire spells it, `None` for "none" (old
/// `seat_effort`: `XHigh` was `max`; the port's `minimal` is sent as `low`).
fn effort_level(text: &str) -> WireResult<Option<&'static str>> {
    match serde_json::from_str::<Value>(text).ok().as_ref().and_then(Value::as_str) {
        Some("none") => Ok(None),
        Some("minimal" | "low") => Ok(Some("low")),
        Some("medium") => Ok(Some("medium")),
        Some("high") => Ok(Some("high")),
        Some("xhigh" | "max") => Ok(Some("max")),
        _ => Err(fail(FailureClass::InvalidRequest, "reasoning_effort")),
    }
}

/// Old `build_anthropic_messages_request`: checks the request against what the model takes, then shapes it.
/// `default_max_output_tokens` is the Setting `wire_messages.max_output_tokens` (old `DEFAULT_MAX_OUTPUT_TOKENS`).
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, default_max_output_tokens: u64, stream: bool) -> WireResult<WireRequest> {
    let mut options = MessagesOptions::from_request(request)?;
    let effort = request.params.get("reasoning_effort").map(|text| effort_level(text)).transpose()?;
    if effort.is_some() {
        // Old thinking controls cannot silently override the effort asked.
        options.thinking = None;
        options.fields.remove("thinking");
    }
    let format = response_format(request)?;
    // Anthropic takes no audio part: no format is named, so an audio part is refused.
    admit(request, limits, &format, options.requires_reasoning(), stream, |_| None)?;

    // The protocol must name a cap: the Setting `wire_messages.max_output_tokens` stands only when none is asked.
    let mut body = wire_params(request, &["reasoning_effort"])?;
    for (key, value) in options.to_wire_fields() {
        body.insert(key, value);
    }
    apply_output_cap(&mut body, "max_tokens", limits, Some(default_max_output_tokens));
    if let Some(effort) = effort {
        let mut output_config = match body.remove("output_config") {
            Some(Value::Object(config)) => config,
            Some(_) => return Err(fail(FailureClass::InvalidRequest, "output_config")),
            None => Map::new(),
        };
        output_config.remove("effort");
        for key in ["reasoning_effort", "reasoning", "thinking", "reasoning_budget"] {
            body.remove(key);
        }
        if let Some(level) = effort {
            output_config.insert("effort".into(), json!(level));
        }
        if !output_config.is_empty() {
            body.insert("output_config".into(), Value::Object(output_config));
        }
    }
    // The Messages API defines no response_format: the OpenAI-shaped key never reaches the wire.
    body.remove("response_format");
    body.insert("model".into(), json!(request.model));
    body.insert("stream".into(), json!(stream));
    let mut messages = Vec::new();
    for message in request.messages.iter().filter(|message| message.role != Role::System) {
        messages.push(wire_message(message)?);
    }
    body.insert("messages".into(), Value::Array(messages));
    let system = request.messages.iter().filter(|message| message.role == Role::System).flat_map(|message| &message.parts).filter_map(text_content).collect::<Vec<_>>().join("\n\n");
    if !system.is_empty() {
        body.insert("system".into(), json!(system));
    }
    if !request.tools.is_empty() {
        body.insert("tools".into(), Value::Array(request.tools.iter().map(wire_tool).collect::<WireResult<_>>()?));
    }
    if let crate::forms::ResponseFormat::JsonSchema { schema, .. } = &format {
        // Structured output is `output_config.format`, merged into any output_config already there.
        let schema: Value = serde_json::from_str(schema).map_err(|_| fail(FailureClass::InvalidRequest, "schema"))?;
        let format = json!({ "type": "json_schema", "schema": schema });
        match body.get_mut("output_config") {
            Some(Value::Object(output_config)) => {
                output_config.insert("format".into(), format);
            }
            Some(_) => return Err(fail(FailureClass::InvalidRequest, "output_config")),
            None => {
                body.insert("output_config".into(), json!({ "format": format }));
            }
        }
    }
    let mut body = Value::Object(body);
    // FIX 4465 C: the host's cache boundaries, at the tier the request's own options ask for (FIX 6029).
    mark_cache(request, &mut body, options.cache)?;
    Ok(WireRequest {
        method: "POST".into(),
        path: PATH.into(),
        query: Vec::new(),
        headers: vec![("content-type".into(), "application/json".into()), ("anthropic-version".into(), VERSION.into())],
        body: serde_json::to_vec(&body).expect("JSON values encode"),
    })
}

/// A part's system text: text and a full or encrypted reasoning part's words; a summary or a count describes the
/// reasoning instead of speaking it, so it never joins the system string.
fn text_content(part: &Part) -> Option<String> {
    match part {
        Part::Text { text, .. } => Some(text.clone()),
        Part::Reasoning { text, kind, .. } if !matches!(kind, ReasoningKind::Summary | ReasoningKind::Count) => Some(text.clone()),
        _ => None,
    }
}

fn wire_message(message: &Message) -> WireResult<Value> {
    let role = if message.role == Role::Assistant { "assistant" } else { "user" };
    let mut content = Vec::new();
    for part in &message.parts {
        if let Some(block) = wire_part(part)? {
            content.push(block);
        }
    }
    Ok(json!({ "role": role, "content": content }))
}

/// Old `anthropic_content_part`: `None` for a part this wire omits (a summary or count reasoning, an encrypted one
/// with no data).
fn wire_part(part: &Part) -> WireResult<Option<Value>> {
    Ok(match part {
        Part::Text { text, .. } => Some(json!({ "type": "text", "text": text })),
        Part::Reasoning { text, signature, kind: ReasoningKind::Full, .. } => {
            let mut object = Map::new();
            object.insert("type".into(), json!("thinking"));
            object.insert("thinking".into(), json!(text));
            if let Some(signature) = signature {
                object.insert("signature".into(), json!(signature));
            }
            Some(Value::Object(object))
        }
        Part::Reasoning { kind: ReasoningKind::Encrypted, data, .. } => data.as_ref().map(|data| json!({ "type": "redacted_thinking", "data": data })),
        Part::Reasoning { .. } => None,
        Part::ToolCall { call_id, name, input, .. } => {
            let input: Value = serde_json::from_str(input).map_err(|_| fail(FailureClass::InvalidRequest, "tool input"))?;
            Some(json!({ "type": "tool_use", "id": call_id, "name": name, "input": input }))
        }
        Part::ToolResult { call_id, output, is_error } => Some(json!({ "type": "tool_result", "tool_use_id": call_id, "content": output, "is_error": is_error })),
        Part::Image { media_type, image: ImageContent::Base64 { data } } => Some(json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } })),
        Part::Image { image: ImageContent::Url { url }, .. } => Some(json!({ "type": "image", "source": { "type": "url", "url": url } })),
        // `admit` refuses audio before any part is built; a vector or a score is no part of a request here.
        Part::Audio { .. } | Part::Vector { .. } | Part::Score { .. } | Part::ImageMask { .. } => return Err(fail(FailureClass::InvalidRequest, "part")),
    })
}

fn wire_tool(tool: &ToolSpec) -> WireResult<Value> {
    let schema: Value = serde_json::from_str(&tool.input_schema).map_err(|_| fail(FailureClass::InvalidRequest, "tool schema"))?;
    Ok(json!({ "name": tool.name, "description": tool.description, "input_schema": schema }))
}

/// One cache boundary of the host's descriptor (old `code_run` `CacheBoundary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boundary {
    Message { message: usize, part: usize },
    Tool { tool: usize },
}

/// Old `cache_boundaries`: none when the request carries no descriptor; one that does not read, or names a part
/// the request does not hold, makes the request invalid.
fn boundaries(request: &SlotRequest) -> WireResult<Vec<Boundary>> {
    let invalid = || fail(FailureClass::InvalidRequest, "cache_boundaries");
    let Some(text) = request.provider_options.get(HOST_OPTIONS) else { return Ok(Vec::new()) };
    let host: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    let Some(list) = host.get(CACHE_BOUNDARIES_KEY) else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or_else(invalid)?;
    let index = |value: &Value, key: &str| value.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).ok_or_else(invalid);
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let boundary = match item.get("at").and_then(Value::as_str) {
            Some("message") => Boundary::Message { message: index(item, "message")?, part: index(item, "part")? },
            Some("tool") => Boundary::Tool { tool: index(item, "tool")? },
            _ => return Err(invalid()),
        };
        let holds = match boundary {
            Boundary::Message { message, part } => request.messages.get(message).is_some_and(|held| part < held.parts.len()),
            Boundary::Tool { tool } => tool < request.tools.len(),
        };
        if !holds {
            return Err(invalid());
        }
        out.push(boundary);
    }
    Ok(out)
}

/// Old `wire/cache.rs` `mark`: the cache marks on the request body for a tier. A boundary on a part this wire omits
/// has no marker; one on a thinking part it sends makes the request invalid; marked system parts end system blocks.
pub fn mark_cache(request: &SlotRequest, body: &mut Value, tier: Option<CacheTier>) -> WireResult<()> {
    let invalid = || fail(FailureClass::InvalidRequest, "cache mark");
    let control = match tier {
        Some(CacheTier::Long) => json!({ "type": "ephemeral", "ttl": "1h" }),
        Some(CacheTier::Short) | None => json!({ "type": "ephemeral" }),
    };
    let mut system = Vec::new();
    for boundary in boundaries(request)? {
        match boundary {
            Boundary::Tool { tool } => mark_block(body.get_mut("tools").and_then(Value::as_array_mut).and_then(|tools| tools.get_mut(tool)), &control)?,
            Boundary::Message { message, part } => {
                let held = &request.messages[message];
                let original = &held.parts[part];
                if held.role == Role::System {
                    if matches!(original, Part::Reasoning { .. }) && text_content(original).is_none() {
                        continue;
                    }
                    system.push((message, part));
                    continue;
                }
                let Some(wire) = wire_part_index(&held.parts, part)? else { continue };
                if matches!(original, Part::Reasoning { .. }) {
                    return Err(invalid());
                }
                // An omitted part shifts every later part's wire index: translated through the same constructor.
                let index = request.messages[..message].iter().filter(|earlier| earlier.role != Role::System).count();
                let block = body.get_mut("messages").and_then(Value::as_array_mut).and_then(|messages| messages.get_mut(index)).and_then(|message| message.get_mut("content")).and_then(Value::as_array_mut).and_then(|content| content.get_mut(wire));
                mark_block(block, &control)?;
            }
        }
    }
    if !system.is_empty() {
        let blocks = system_blocks(request, &system, &control)?;
        body.as_object_mut().ok_or_else(invalid)?.insert("system".into(), blocks);
    }
    Ok(())
}

/// The wire block a message part became, counted through the same constructor that built the blocks.
fn wire_part_index(parts: &[Part], part: usize) -> WireResult<Option<usize>> {
    let mut wire = 0;
    for (at, candidate) in parts.iter().enumerate() {
        let sent = wire_part(candidate)?.is_some();
        if at == part {
            return Ok(sent.then_some(wire));
        }
        if sent {
            wire += 1;
        }
    }
    Ok(None)
}

fn mark_block(block: Option<&mut Value>, control: &Value) -> WireResult<()> {
    let block = block.and_then(Value::as_object_mut).ok_or_else(|| fail(FailureClass::InvalidRequest, "cache mark"))?;
    block.insert("cache_control".into(), control.clone());
    Ok(())
}

/// The system text as blocks, one ending at each marked part; their texts in order are the plain system string.
/// `marks` is sorted by construction (boundaries in the request's order are looked up through a set).
fn system_blocks(request: &SlotRequest, marks: &[(usize, usize)], control: &Value) -> WireResult<Value> {
    let marks: std::collections::BTreeSet<(usize, usize)> = marks.iter().copied().collect();
    let (mut blocks, mut text, mut first) = (Vec::new(), String::new(), true);
    for (index, message) in request.messages.iter().enumerate().filter(|(_, message)| message.role == Role::System) {
        for (part, content) in message.parts.iter().enumerate() {
            let marked = marks.contains(&(index, part));
            let Some(words) = text_content(content) else {
                if marked {
                    return Err(fail(FailureClass::InvalidRequest, "cache mark"));
                }
                continue;
            };
            if !first {
                text.push_str("\n\n");
            }
            first = false;
            text.push_str(&words);
            if marked {
                blocks.push(json!({ "type": "text", "text": std::mem::take(&mut text), "cache_control": control }));
            }
        }
    }
    if !text.is_empty() {
        blocks.push(json!({ "type": "text", "text": text }));
    }
    Ok(Value::Array(blocks))
}

/// Old `anthropic_finish_reason`; a reply that names no stop reason made no claim (`unreported`).
fn finish_reason(reason: Option<&str>) -> Finish {
    match reason {
        Some("end_turn" | "stop_sequence") => Finish::Stop,
        Some("max_tokens") => Finish::Length,
        Some("tool_use") => Finish::ToolCalls,
        Some("refusal" | "content_filter") => Finish::ContentFiltered,
        Some(other) => Finish::of_provider(other),
        None => Finish::Other { name: "unreported".into() },
    }
}

/// Old `parse_anthropic_messages_response`. Any block kind but text, reasoning and a client tool call fails the
/// decode (F14 H122). A body with no usage reports none (the old code read it as zero).
pub fn parse_response(body: &Value) -> WireResult<Served> {
    let finish = finish_reason(body.get("stop_reason").and_then(Value::as_str));
    let blocks = body.get("content").and_then(Value::as_array).ok_or_else(|| fail(FailureClass::Empty, "content"))?;
    let unreadable = || fail(FailureClass::InvalidRequest, "block");
    let mut parts = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = block.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                    parts.push(Part::Text { text: text.to_owned(), signature: None });
                }
            }
            Some("thinking") => {
                let text = block.get("thinking").or_else(|| block.get("text")).and_then(Value::as_str).unwrap_or_default();
                let signature = block.get("signature").and_then(Value::as_str).map(str::to_owned);
                if !text.is_empty() || signature.is_some() {
                    parts.push(Part::Reasoning { text: text.to_owned(), signature, kind: ReasoningKind::Full, data: None });
                }
            }
            Some("tool_use") => {
                let call_id = block.get("id").and_then(Value::as_str).ok_or_else(unreadable)?;
                let name = block.get("name").and_then(Value::as_str).ok_or_else(unreadable)?;
                let input = block.get("input").cloned().unwrap_or(Value::Null).to_string();
                parts.push(Part::ToolCall { call_id: call_id.to_owned(), name: name.to_owned(), input, signature: None });
            }
            Some("redacted_thinking") => {
                let data = block.get("data").and_then(Value::as_str).ok_or_else(unreadable)?;
                parts.push(Part::Reasoning { text: String::new(), signature: None, kind: ReasoningKind::Encrypted, data: Some(data.to_owned()) });
            }
            _ => return Err(unreadable()),
        }
    }
    if parts.is_empty() {
        return Err(Failure::of(if finish == Finish::ContentFiltered { FailureClass::ContentFiltered } else { FailureClass::Empty }));
    }
    let usage = reported_usage(body).map(parse_usage);
    let model_answered = body.get("model").and_then(Value::as_str).map(str::to_owned);
    Ok((parts, Terminal { finish, usage, model_answered, partial: None }))
}

// A null report, unlike a report of zero tokens, supplies no counts.
fn reported_usage(body: &Value) -> Option<&Value> {
    body.get("usage").filter(|usage| !usage.is_null())
}

/// Old `parse_anthropic_usage`: the input total counts the cache reads and writes in (FIX 15702 reads a relayed
/// reply through it too); output is all text.
pub fn parse_usage(usage: &Value) -> Usage {
    let field = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let (input, cache_read, cache_write, output) = (field("input_tokens"), field("cache_read_input_tokens"), field("cache_creation_input_tokens"), field("output_tokens"));
    Usage { input: InputUsage { total: input.saturating_add(cache_read).saturating_add(cache_write), cache_read, cache_write }, output: OutputUsage { total: output, text: output, reasoning: 0 } }
}

/// Old `classify_anthropic_status`: a status, its headers (the reset of a 429) and its body become one failure.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    let body: Value = serde_json::from_slice(reply.body).unwrap_or(Value::Null);
    let status = reply.status;
    let error_type = body.get("error").and_then(|error| error.get("type")).and_then(Value::as_str);
    if matches!(error_type, Some("content_filter_error" | "content_filtered")) || status == 451 {
        return Failure::of(FailureClass::ContentFiltered);
    }
    if is_limit_status(status, &body) {
        return limit_failure(status, reply.headers, &body);
    }
    // A request error's status is the answer, whatever type its body names.
    if matches!(status, 400 | 404 | 413 | 422) {
        return Failure::of(FailureClass::InvalidRequest);
    }
    match error_type {
        Some("rate_limit_error") => return limit_failure(status, reply.headers, &body),
        Some("overloaded_error" | "api_error") => return fail(FailureClass::ServerError, error_type.unwrap_or_default()),
        Some("authentication_error" | "permission_error") => return Failure::of(FailureClass::Auth),
        Some("invalid_request_error" | "not_found_error") => return Failure::of(FailureClass::InvalidRequest),
        _ => {}
    }
    Failure::of(match status {
        408 | 504 => FailureClass::Timeout,
        500..=599 => FailureClass::ServerError,
        401 | 403 => FailureClass::Auth,
        _ => FailureClass::InvalidRequest,
    })
}

/// Old `stream.rs` `AnthropicMessagesStreamAccumulator`: the provider's block-indexed events, one at a time, as
/// the port's. A signature's fragments gather by block and are set on it as the block stops (the old code set the
/// whole signature so far at each fragment, a copy that grows with each one).
#[derive(Debug, Default)]
pub struct MessagesStream {
    assembly: Assembly,
    tools: BTreeMap<u64, (String, String, Option<Value>)>,
    tool_has_delta: std::collections::BTreeSet<u64>,
    signatures: BTreeMap<u64, String>,
    usage: Option<Usage>,
    model_answered: Option<String>,
    finish: Option<Finish>,
}

impl MessagesStream {
    pub fn new() -> MessagesStream {
        MessagesStream::default()
    }
    /// Old `push_event`. F14 H122: an opening message that carries blocks, or is no object, fails the stream; a
    /// block or delta of a kind this reader does not know fails it; an error event is classed by the status it
    /// stands for.
    pub fn push_event(&mut self, event: Value) -> WireResult<Vec<StreamEvent>> {
        if self.assembly.is_done() {
            return Ok(Vec::new());
        }
        let unreadable = || fail(FailureClass::InvalidRequest, "event");
        let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
        let id = format!("block-{index}");
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let mut events = Vec::new();
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                let message = match event.get("message") {
                    None | Some(Value::Null) => None,
                    Some(message @ Value::Object(_)) => Some(message),
                    Some(_) => return Err(unreadable()),
                };
                match message.and_then(|message| message.get("content")) {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(blocks)) if blocks.is_empty() => {}
                    Some(_) => return Err(unreadable()),
                }
                self.model_answered = message.and_then(|message| text(message, "model"));
                if let Some(usage) = message.and_then(reported_usage) {
                    self.usage = Some(parse_usage(usage));
                }
            }
            Some("content_block_start") => {
                let block = event.get("content_block").unwrap_or(&Value::Null);
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => events.extend(self.assembly.text(&id, &text(block, "text").unwrap_or_default(), None)?),
                    Some("thinking") => {
                        let signature = text(block, "signature");
                        if let Some(signature) = &signature {
                            self.signatures.insert(index, signature.clone());
                        }
                        events.extend(self.assembly.reasoning(&id, &text(block, "thinking").unwrap_or_default(), signature, ReasoningKind::Full, None)?);
                    }
                    Some("redacted_thinking") => {
                        let data = text(block, "data").ok_or_else(unreadable)?;
                        events.extend(self.assembly.reasoning(&id, "", None, ReasoningKind::Encrypted, Some(data))?);
                    }
                    Some("tool_use") => {
                        let call_id = text(block, "id").ok_or_else(unreadable)?;
                        let name = text(block, "name").ok_or_else(unreadable)?;
                        events.extend(self.assembly.tool(&id, &call_id, &name, "", None)?);
                        self.tools.insert(index, (call_id, name, block.get("input").cloned()));
                    }
                    _ => return Err(unreadable()),
                }
            }
            Some("content_block_delta") => {
                let delta = event.get("delta").unwrap_or(&Value::Null);
                match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => events.extend(self.assembly.text(&id, &text(delta, "text").ok_or_else(unreadable)?, None)?),
                    Some("thinking_delta") => events.extend(self.assembly.reasoning(&id, &text(delta, "thinking").ok_or_else(unreadable)?, None, ReasoningKind::Full, None)?),
                    Some("signature_delta") => {
                        let fragment = delta.get("signature").and_then(Value::as_str).ok_or_else(unreadable)?;
                        events.extend(self.assembly.reasoning(&id, "", None, ReasoningKind::Full, None)?);
                        self.signatures.entry(index).or_default().push_str(fragment);
                    }
                    Some("input_json_delta") => {
                        let (call_id, name, _) = self.tools.get(&index).ok_or_else(unreadable)?;
                        self.tool_has_delta.insert(index);
                        let fragment = delta.get("partial_json").and_then(Value::as_str).ok_or_else(unreadable)?;
                        events.extend(self.assembly.tool(&id, call_id, name, fragment, None)?);
                    }
                    _ => return Err(unreadable()),
                }
            }
            Some("content_block_stop") => {
                if let Some((call_id, name, input)) = self.tools.get(&index)
                    && !self.tool_has_delta.contains(&index)
                {
                    let input = input.clone().unwrap_or_else(|| json!({})).to_string();
                    events.extend(self.assembly.tool(&id, call_id, name, &input, None)?);
                }
                if let Some(signature) = self.signatures.remove(&index) {
                    events.extend(self.assembly.reasoning(&id, "", Some(signature), ReasoningKind::Full, None)?);
                }
                events.push(self.assembly.end(&id)?);
            }
            Some("message_delta") => {
                if let Some(usage) = reported_usage(&event) {
                    let parsed = parse_usage(usage);
                    let held = self.usage.get_or_insert_with(Usage::default);
                    if usage.get("input_tokens").is_some() {
                        held.input = parsed.input;
                    }
                    if usage.get("output_tokens").is_some() {
                        held.output = parsed.output;
                    }
                }
                if let Some(reason) = event.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.finish = Some(finish_reason(Some(reason)));
                }
            }
            Some("message_stop") => return self.finish_message(),
            Some("error") => {
                let body = serde_json::to_vec(&event).expect("JSON values encode");
                return Err(classify_status(WireReply { status: stream_error_status(&event), headers: &[], body: &body }));
            }
            _ => {}
        }
        Ok(events)
    }

    fn finish_message(&mut self) -> WireResult<Vec<StreamEvent>> {
        let finish = self.finish.clone().unwrap_or_else(|| finish_reason(None));
        let mut events = self.assembly.finish(self.usage, finish)?;
        if let Some(StreamEvent::Done { terminal, .. }) = events.last_mut() {
            terminal.model_answered = self.model_answered.take();
        }
        Ok(events)
    }

    /// Old `abort_with_usage`.
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        self.assembly.abort(usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CallKind, Route};

    fn request(messages: Vec<Message>) -> SlotRequest {
        SlotRequest {
            kind: CallKind::Generate,
            model: "claude-stand-in".into(),
            route: Route { provider: "anthropic".into(), codec: "anthropic.messages".into(), host: None, base_path: "/v1".into(), login: None },
            messages,
            tools: Vec::new(),
            params: BTreeMap::new(),
            provider_options: BTreeMap::new(),
            schema: None,
            deadline: None, limits: crate::forms::ModelLimits::not_stated(), voice: None, raw_controls: Vec::new(),
        }
    }

    fn text(role: Role, words: &str) -> Message {
        Message { role, parts: vec![Part::Text { text: words.into(), signature: None }] }
    }

    fn body_of(request: &SlotRequest) -> Value {
        serde_json::from_slice(&build_request(request, &ModelLimits::not_stated(), 4096, false).expect("builds").body).expect("JSON")
    }

    /// Old test: a reply that names no stop reason is not a stop.
    #[test]
    fn a_reply_that_names_no_stop_reason_is_not_a_stop() {
        let content = json!([{ "type": "text", "text": "{\"violation\":0}" }]);
        for body in [json!({ "content": content }), json!({ "content": content, "stop_reason": null }), json!({ "content": content, "stop_reason": 7 })] {
            assert_ne!(parse_response(&body).expect("decodes").1.finish, Finish::Stop, "{body}");
        }
        assert_eq!(parse_response(&json!({ "content": content, "stop_reason": "end_turn" })).expect("decodes").1.finish, Finish::Stop);
    }

    /// Old test (F14 H122): any block kind but text, reasoning and a client tool call fails the decode.
    #[test]
    fn an_unreadable_block_never_decodes_as_a_finished_answer() {
        let allow = json!({ "type": "text", "text": "{\"violation\":0}" });
        for block in [json!({ "type": "server_tool_use", "id": "call-1", "name": "web_search", "input": {} }), json!({ "type": "mcp_tool_use", "id": "call-1", "name": "check_policy", "input": {} }), json!({ "id": "call-1", "name": "check_policy", "input": {} })] {
            assert!(parse_response(&json!({ "content": [allow.clone(), block], "stop_reason": "end_turn" })).is_err());
        }
        let answer = parse_response(&json!({ "content": [{ "type": "redacted_thinking", "data": "opaque" }, allow], "stop_reason": "end_turn" })).expect("redacted reasoning decodes");
        assert_eq!(answer.1.finish, Finish::Stop);
    }

    /// Old test (F14 H122, round 9): an opening message that carries blocks, or is no object, fails the stream;
    /// the ordinary opening with empty content streams.
    #[test]
    fn an_opening_message_with_blocks_never_finishes_as_a_tool_free_answer() {
        let tool = json!({ "type": "tool_use", "id": "call-1", "name": "check_policy", "input": {} });
        for message in [json!({ "role": "assistant", "content": [tool], "usage": { "input_tokens": 3 } }), json!({ "role": "assistant", "content": tool }), json!([{ "content": [tool] }])] {
            assert!(MessagesStream::new().push_event(json!({ "type": "message_start", "message": message })).is_err(), "{message}");
        }
        MessagesStream::new().push_event(json!({ "type": "message_start", "message": { "role": "assistant", "content": [], "usage": { "input_tokens": 3 } } })).expect("the ordinary opening streams");
    }

    /// The stream's blocks by index: thinking with its signature fragments, a tool whose input came whole at its
    /// start, the stop reason and usage of the message's delta; an error event is classed.
    #[test]
    fn a_stream_reads_its_blocks_as_the_old_stream_did() {
        let mut stream = MessagesStream::new();
        for event in [
            json!({ "type": "message_start", "message": { "content": [], "usage": { "input_tokens": 3 } } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking", "thinking": "" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "hmm" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "si" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "gned" } }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "tool_use", "id": "call-1", "name": "f", "input": { "a": 1 } } }),
            json!({ "type": "content_block_stop", "index": 1 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 9 } }),
        ] {
            stream.push_event(event).expect("streams");
        }
        let events = stream.push_event(json!({ "type": "message_stop" })).expect("ends");
        let Some(StreamEvent::Done { message, terminal }) = events.last() else { panic!("no end: {events:?}") };
        assert_eq!(message.parts[0], Part::Reasoning { text: "hmm".into(), signature: Some("signed".into()), kind: ReasoningKind::Full, data: None });
        assert_eq!(message.parts[1], Part::ToolCall { call_id: "call-1".into(), name: "f".into(), input: "{\"a\":1}".into(), signature: None });
        assert_eq!((terminal.finish.clone(), terminal.usage.map(|usage| (usage.input.total, usage.output.total))), (Finish::ToolCalls, Some((3, 9))));
        assert_eq!(MessagesStream::new().push_event(json!({ "type": "error", "error": { "type": "overloaded_error" } })).unwrap_err().class, FailureClass::ServerError);
    }

    /// The system messages join into one string; the others are the wire's messages; max_tokens falls back to the
    /// Setting; a response_format never reaches the wire; a schema is `output_config.format`.
    #[test]
    fn a_request_is_shaped_as_the_old_wire_shaped_it() {
        let mut asked = request(vec![text(Role::System, "rule one"), text(Role::System, "rule two"), text(Role::User, "hello")]);
        asked.params.insert("response_format".into(), "{}".into());
        asked.schema = Some("{\"type\":\"object\"}".into());
        let body = body_of(&asked);
        assert_eq!(body["system"], json!("rule one\n\nrule two"));
        assert_eq!(body["messages"], json!([{ "role": "user", "content": [{ "type": "text", "text": "hello" }] }]));
        assert_eq!(body["max_tokens"], json!(4096));
        assert!(body.get("response_format").is_none());
        assert_eq!(body["output_config"]["format"]["type"], json!("json_schema"));
    }

    /// An effort asked drops the thinking options and is `output_config.effort`; `none` sends none.
    #[test]
    fn an_effort_overrides_the_thinking_options() {
        let mut asked = request(vec![text(Role::User, "hello")]);
        asked.provider_options.insert("anthropic".into(), "{\"thinking\":{\"type\":\"enabled\",\"budget_tokens\":1024}}".into());
        asked.params.insert("reasoning_effort".into(), "\"high\"".into());
        let body = body_of(&asked);
        assert!(body.get("thinking").is_none());
        assert_eq!(body["output_config"]["effort"], json!("high"));
        asked.params.insert("reasoning_effort".into(), "\"none\"".into());
        assert!(body_of(&asked).get("output_config").is_none());
    }

    /// FIX 4465 C and FIX 6029: a marked part carries the bare marker by default and the one hour marker only when
    /// the request's own options ask; tiers that differ take the shortest; a marked system part ends its block.
    #[test]
    fn fix_6029_cache_marks_take_the_shortest_tier_asked() {
        let mut asked = request(vec![text(Role::System, "rule"), text(Role::User, "hello")]);
        asked.provider_options.insert(HOST_OPTIONS.into(), "{\"cache_boundaries\":[{\"at\":\"message\",\"message\":0,\"part\":0},{\"at\":\"message\",\"message\":1,\"part\":0}]}".into());
        let body = body_of(&asked);
        assert_eq!(body["system"], json!([{ "type": "text", "text": "rule", "cache_control": { "type": "ephemeral" } }]));
        assert_eq!(body["messages"][0]["content"][0]["cache_control"], json!({ "type": "ephemeral" }));
        asked.provider_options.insert("anthropic".into(), "{\"extra\":{\"cache_control\":{\"type\":\"ephemeral\",\"ttl\":\"1h\"}}}".into());
        assert_eq!(body_of(&asked)["messages"][0]["content"][0]["cache_control"], json!({ "type": "ephemeral", "ttl": "1h" }));
        asked.provider_options.insert("anthropic".into(), "{\"a\":{\"cache_control\":{\"type\":\"ephemeral\",\"ttl\":\"1h\"}},\"b\":{\"cache_control\":{\"type\":\"ephemeral\"}}}".into());
        assert_eq!(body_of(&asked)["messages"][0]["content"][0]["cache_control"], json!({ "type": "ephemeral" }));
        asked.provider_options.insert(HOST_OPTIONS.into(), "{\"cache_boundaries\":[{\"at\":\"message\",\"message\":5,\"part\":0}]}".into());
        assert!(build_request(&asked, &ModelLimits::not_stated(), 4096, false).is_err());
    }

    /// An audio part is refused: this wire names no audio format.
    #[test]
    fn an_audio_part_is_refused() {
        let asked = request(vec![Message { role: Role::User, parts: vec![Part::Audio { media_type: "audio/wav".into(), data: "AA==".into() }] }]);
        assert_eq!(build_request(&asked, &ModelLimits::not_stated(), 4096, false).unwrap_err().class, FailureClass::InvalidRequest);
    }

    /// Usage counts the cache reads and writes into the input total; a status is classed as the old wire did.
    #[test]
    fn usage_and_status_read_as_the_old_wire_read_them() {
        let usage = parse_usage(&json!({ "input_tokens": 10, "cache_read_input_tokens": 5, "cache_creation_input_tokens": 2, "output_tokens": 7 }));
        assert_eq!((usage.input.total, usage.input.cache_read, usage.input.cache_write, usage.output.text), (17, 5, 2, 7));
        let class = |status: u16, body: &str| classify_status(WireReply { status, headers: &[], body: body.as_bytes() }).class;
        assert_eq!(class(400, "{\"error\":{\"type\":\"content_filter_error\"}}"), FailureClass::ContentFiltered);
        assert_eq!(class(429, "{}"), FailureClass::RateLimited);
        assert_eq!(class(400, "{\"error\":{\"type\":\"rate_limit_error\"}}"), FailureClass::InvalidRequest);
        assert_eq!(class(529, "{\"error\":{\"type\":\"overloaded_error\"}}"), FailureClass::ServerError);
        assert_eq!(class(403, "{\"error\":{\"type\":\"permission_error\"}}"), FailureClass::Auth);
        assert_eq!(class(504, "{}"), FailureClass::Timeout);
    }
}
