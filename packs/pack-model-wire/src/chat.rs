// PORTED FROM crates/oneiron-llm/src/openai_compat/wire.rs @ fc850abbb26
//! The chat completions codec. PORT of `crates/oneiron-llm/src/openai_compat/wire.rs` (583), `openai_compat/stream.rs`
//! (263, the accumulator; its `Stream` over the transport is not carried) and `openai_compat/options.rs` (84). Values
//! in, values out. Below it, what every wire of this crate shares.

use crate::capabilities::admit;
use crate::forms::{Failure, FailureClass, Finish, ImageContent, InputUsage, Message, ModelLimits, OutputUsage, Part, ReasoningKind, ResponseFormat, Role, SlotRequest, Served, SpentKind, StreamEvent, Terminal, Usage, WireReply, WireRequest, WireResult};
use serde_json::{Value, json};

/// The path of a chat request after the route's base path (old `backend.rs` `DEFAULT_CHAT_ENDPOINT_PATH`).
pub const PATH: &str = "/chat/completions";

/// Old `options.rs` `OpenAiProviderOptions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatOptions {
    pub fields: std::collections::BTreeMap<String, Value>,
    pub reasoning: Option<ReasoningOptions>,
}

/// Old `options.rs` `OpenAiReasoningOptions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReasoningOptions {
    pub effort: Option<String>,
}

impl ChatOptions {
    pub const NAMESPACE: &'static str = "openai";
    /// Old `from_request` and `from_namespaced_value`: `parallel_tool_calls` must be a boolean and `reasoning` an
    /// object (its `effort` a string); every other field is kept raw.
    pub fn from_request(request: &SlotRequest) -> WireResult<ChatOptions> {
        let Some(text) = request.provider_options.get(Self::NAMESPACE) else { return Ok(ChatOptions::default()) };
        let value: Value = serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, "openai options"))?;
        let object = value.as_object().ok_or_else(|| fail(FailureClass::InvalidRequest, "openai options"))?;
        let mut options = ChatOptions::default();
        for (key, value) in object {
            match key.as_str() {
                "parallel_tool_calls" if !value.is_boolean() => return Err(fail(FailureClass::InvalidRequest, "parallel_tool_calls")),
                "reasoning" => {
                    let reasoning = value.as_object().ok_or_else(|| fail(FailureClass::InvalidRequest, "reasoning"))?;
                    let effort = match reasoning.get("effort") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(effort)) => Some(effort.clone()),
                        Some(_) => return Err(fail(FailureClass::InvalidRequest, "reasoning")),
                    };
                    options.reasoning = Some(ReasoningOptions { effort });
                }
                _ => {
                    options.fields.insert(key.clone(), value.clone());
                }
            }
        }
        Ok(options)
    }
    /// Old `to_wire_fields`.
    pub fn to_wire_fields(&self) -> std::collections::BTreeMap<String, Value> {
        let mut fields = self.fields.clone();
        if let Some(reasoning) = &self.reasoning {
            fields.insert("reasoning".into(), reasoning.effort.as_ref().map_or_else(|| json!({}), |effort| json!({ "effort": effort })));
        }
        fields
    }
    /// Old `requires_reasoning`.
    pub fn requires_reasoning(&self) -> bool {
        self.reasoning.is_some()
    }
}

/// Old `build_openai_chat_request`. Not carried (the port's request holds no catalogue row, MW-3): the solo flag,
/// the prefill `prefix` mark, the reasoning history of an assistant message and the unversioned path; a local
/// model's `chat_template_kwargs` for the effort (the port's request names no locality).
// NAMES[model-routing]: the port's request carries the model's limits and no other field of its row, so these old
// rules have no input yet:
// the solo flag, the prefill mark, the reasoning history of an assistant message, the unversioned chat path, a local
// model's `chat_template_kwargs` for the effort, and the binding of the usage to the model asked (old FIX 8314).
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, stream: bool) -> WireResult<WireRequest> {
    let options = ChatOptions::from_request(request)?;
    let format = response_format(request)?;
    admit(request, limits, &format, options.requires_reasoning(), stream, audio_format)?;
    let mut body = wire_params(request, &["reasoning_effort", "max_output_tokens"])?;
    if let Some(text) = request.params.get("max_output_tokens") {
        body.insert("max_tokens".into(), serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, "max_output_tokens"))?);
    }
    for (key, value) in options.to_wire_fields() {
        body.insert(key, value);
    }
    if let Some(text) = request.params.get("reasoning_effort") {
        let effort = serde_json::from_str::<Value>(text).ok().and_then(|value| value.as_str().map(str::to_owned)).ok_or_else(|| fail(FailureClass::InvalidRequest, "reasoning_effort"))?;
        let reasoning = match body.remove("reasoning") {
            Some(Value::Object(mut options)) => {
                options.remove("effort");
                Some(options)
            }
            Some(_) => return Err(fail(FailureClass::InvalidRequest, "reasoning")),
            None => None,
        };
        for key in ["reasoning_effort", "thinking", "output_config", "reasoning_budget"] {
            body.remove(key);
        }
        if effort != "none" {
            if let Some(options) = reasoning.filter(|options| !options.is_empty()) {
                body.insert("reasoning".into(), Value::Object(options));
            }
            body.insert("reasoning_effort".into(), json!(effort));
        }
    }
    body.insert("model".into(), json!(request.model));
    let mut messages = Vec::with_capacity(request.messages.len());
    for message in &request.messages {
        messages.push(wire_message(message)?);
    }
    body.insert("messages".into(), Value::Array(messages));
    body.insert("stream".into(), json!(stream));
    if stream {
        body.insert("stream_options".into(), json!({ "include_usage": true }));
    }
    if !request.tools.is_empty() {
        let mut tools = Vec::with_capacity(request.tools.len());
        for tool in &request.tools {
            let schema: Value = serde_json::from_str(&tool.input_schema).map_err(|_| fail(FailureClass::InvalidRequest, "tool schema"))?;
            tools.push(json!({ "type": "function", "function": { "name": tool.name, "description": tool.description, "parameters": schema } }));
        }
        body.insert("tools".into(), Value::Array(tools));
    }
    if let ResponseFormat::JsonSchema { schema, .. } = &format {
        let schema: Value = serde_json::from_str(schema).map_err(|_| fail(FailureClass::InvalidRequest, "schema"))?;
        body.insert("response_format".into(), json!({ "type": "json_schema", "json_schema": { "name": "oneiron_response", "schema": schema } }));
    }
    Ok(WireRequest {
        method: "POST".into(),
        path: PATH.into(),
        query: Vec::new(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&Value::Object(body)).expect("JSON values encode"),
    })
}

/// Old `openai_message`: a tool message is its first result; reasoning that is not full is not sent; one text part
/// is a plain string.
fn wire_message(message: &Message) -> WireResult<Value> {
    if message.role == Role::Tool
        && let Some(Part::ToolResult { call_id, output, .. }) = message.parts.first()
    {
        return Ok(json!({ "role": "tool", "tool_call_id": call_id, "content": output }));
    }
    let role = match message.role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    };
    let (mut content, mut tool_calls) = (Vec::new(), Vec::new());
    for part in &message.parts {
        match part {
            Part::Reasoning { kind: ReasoningKind::Summary | ReasoningKind::Encrypted | ReasoningKind::Count, .. } => {}
            Part::Text { text, .. } | Part::Reasoning { text, .. } => content.push(json!({ "type": "text", "text": text })),
            Part::Image { media_type, image } => {
                let url = match image {
                    ImageContent::Base64 { data } => format!("data:{media_type};base64,{data}"),
                    ImageContent::Url { url } => url.clone(),
                };
                content.push(json!({ "type": "image_url", "image_url": { "url": url } }));
            }
            Part::Audio { media_type, data } => content.push(json!({ "type": "input_audio", "input_audio": { "data": data, "format": audio_format(media_type).unwrap_or_default() } })),
            Part::ToolCall { call_id, name, input, .. } => tool_calls.push(json!({ "id": call_id, "type": "function", "function": { "name": name, "arguments": input } })),
            Part::ToolResult { output, .. } => content.push(json!({ "type": "text", "text": output })),
            Part::Vector { .. } | Part::Score { .. } | Part::ImageMask { .. } => return Err(fail(FailureClass::InvalidRequest, "part")),
        }
    }
    let mut object = serde_json::Map::new();
    object.insert("role".into(), json!(role));
    let single = (content.len() == 1).then(|| content[0].get("text").and_then(Value::as_str).map(str::to_owned)).flatten();
    object.insert("content".into(), single.map_or(Value::Array(content), Value::String));
    if !tool_calls.is_empty() {
        object.insert("tool_calls".into(), Value::Array(tool_calls));
    }
    Ok(Value::Object(object))
}

/// Old `openai_finish_reason`; none reported is `unreported`.
fn finish_reason(reason: Option<&str>) -> Finish {
    match reason {
        Some("stop") => Finish::Stop,
        Some("length") => Finish::Length,
        Some("tool_calls" | "function_call") => Finish::ToolCalls,
        Some("content_filter") => Finish::ContentFiltered,
        Some(other) => Finish::Other { name: other.to_owned() },
        None => Finish::Other { name: "unreported".into() },
    }
}

/// Old `parse_openai_chat_response`. `refusal_message_max_bytes` is the Setting
/// `wire_chat.refusal_message_max_bytes` (old `MAX_REFUSAL_MESSAGE_BYTES`). The old code cut a 400's message to it
/// in `classify_openai_status`; a failure's detail carries no words of the far side here (only its code), so the
/// bound is kept as this parameter and names nothing yet. A legacy `function_call` or an unreadable tool call fails
/// the decode; the token scores have no place in the port's answer.
// NAMES[model-routing]: the port's answer has no place for token scores (old `logprobs`): they are not shown.
pub fn parse_response(body: &Value, refusal_message_max_bytes: usize) -> WireResult<Served> {
    let _ = refusal_message_max_bytes;
    let empty = || fail(FailureClass::Empty, "choices");
    let choice = body.get("choices").and_then(Value::as_array).and_then(|choices| choices.first()).ok_or_else(empty)?;
    let message = choice.get("message").and_then(Value::as_object).ok_or_else(empty)?;
    let finish = finish_reason(choice.get("finish_reason").and_then(Value::as_str));
    let mut parts = Vec::new();
    if let Some(text) = message.get("content").and_then(Value::as_str).filter(|text| !text.is_empty()) {
        parts.push(Part::Text { text: text.to_owned(), signature: None });
    }
    if let Some(reasoning) = message.get("reasoning_content").or_else(|| message.get("reasoning")).and_then(Value::as_str).filter(|text| !text.is_empty()) {
        parts.push(Part::Reasoning { text: reasoning.to_owned(), signature: None, kind: ReasoningKind::Full, data: None });
    }
    match message.get("tool_calls") {
        None | Some(Value::Null) => {}
        Some(Value::Array(calls)) => {
            for call in calls {
                parts.push(tool_call(call).ok_or_else(|| fail(FailureClass::InvalidRequest, "tool call"))?);
            }
        }
        Some(_) => return Err(fail(FailureClass::InvalidRequest, "tool calls")),
    }
    if message.get("function_call").is_some_and(|call| !call.is_null()) {
        return Err(fail(FailureClass::InvalidRequest, "function_call"));
    }
    if parts.is_empty() {
        return Err(Failure::of(if finish == Finish::ContentFiltered { FailureClass::ContentFiltered } else { FailureClass::Empty }));
    }
    let usage = body.get("usage").map(parse_usage);
    let model_answered = body.get("model").and_then(Value::as_str).map(str::to_owned);
    Ok((parts, Terminal { finish, usage, model_answered }))
}

/// Old `parse_openai_tool_call`: arguments that are not JSON are kept as one JSON string.
fn tool_call(call: &Value) -> Option<Part> {
    let function = call.get("function")?;
    let call_id = call.get("id")?.as_str()?.to_owned();
    let name = function.get("name")?.as_str()?.to_owned();
    let arguments = function.get("arguments").and_then(Value::as_str).unwrap_or("{}");
    let input = serde_json::from_str::<Value>(arguments).unwrap_or_else(|_| Value::String(arguments.to_owned())).to_string();
    Some(Part::ToolCall { call_id, name, input, signature: None })
}

/// Old `openai_audio_format`.
pub fn audio_format(media_type: &str) -> Option<&'static str> {
    match media_type.to_ascii_lowercase().as_str() {
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => Some("wav"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        _ => None,
    }
}

/// Old `parse_openai_usage`: cached prompt tokens are reads; reasoning tokens come out of the text.
pub fn parse_usage(usage: &Value) -> Usage {
    let field = |value: Option<&Value>, key: &str| value.and_then(|value| value.get(key)).and_then(Value::as_u64).unwrap_or(0);
    let (prompt, completion) = (field(Some(usage), "prompt_tokens"), field(Some(usage), "completion_tokens"));
    let cached = field(usage.get("prompt_tokens_details"), "cached_tokens");
    let reasoning = field(usage.get("completion_tokens_details"), "reasoning_tokens");
    Usage { input: InputUsage { total: prompt, cache_read: cached, cache_write: 0 }, output: OutputUsage { total: completion, text: completion.saturating_sub(reasoning), reasoning } }
}

/// Old `classify_openai_status`: the Responses and embeddings codecs and the hosted wires name it too. A 400's
/// detail is the provider's error code, never its message.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    let body: Value = serde_json::from_slice(reply.body).unwrap_or(Value::Null);
    let status = reply.status;
    let filtered = body.get("error").is_some_and(|error| error.get("code").or_else(|| error.get("type")).and_then(Value::as_str).is_some_and(|code| code == "content_filter" || code == "content_filtered"));
    if filtered || status == 451 {
        return Failure::of(FailureClass::ContentFiltered);
    }
    if is_limit_status(status, &body) {
        return limit_failure(status, reply.headers, &body);
    }
    let code = body.pointer("/error/code").and_then(Value::as_str).unwrap_or_default();
    match status {
        408 | 504 => Failure::of(FailureClass::Timeout),
        500..=599 => Failure::of(FailureClass::ServerError),
        401 | 403 => Failure::of(FailureClass::Auth),
        400 if code == "context_length_exceeded" => fail(FailureClass::ContextExceeded, code),
        400 => fail(FailureClass::InvalidRequest, code),
        _ => Failure::of(FailureClass::InvalidRequest),
    }
}

/// Old `stream.rs` `OpenAiCompatStreamAccumulator`: one choice's text, reasoning and tool fragments, the tools by
/// their index. Not carried: the binding of the usage to the admitted model (FIX 8314; the port's answer has no
/// receipts).
#[derive(Debug, Default)]
pub struct ChatStream {
    assembly: Assembly,
    tools: std::collections::BTreeMap<u64, (String, String)>,
    usage: Option<Usage>,
    pending_finish: Option<Finish>,
}

impl ChatStream {
    pub fn new() -> ChatStream {
        ChatStream::default()
    }
    /// Old `push_chunk`: an error inside the stream is classed by the status it stands for; choices, a choice, a
    /// delta or tool calls of a shape this reader cannot walk, a choice other than the first, or a legacy
    /// `function_call` fail the decode.
    pub fn push_chunk(&mut self, chunk: Value) -> WireResult<Vec<StreamEvent>> {
        if self.assembly.is_done() {
            return Ok(Vec::new());
        }
        let unreadable = || fail(FailureClass::InvalidRequest, "chunk");
        if chunk.get("error").is_some_and(|error| error.is_object() || error.is_string()) {
            let body = serde_json::to_vec(&chunk).expect("JSON values encode");
            return Err(classify_status(WireReply { status: stream_error_status(&chunk), headers: &[], body: &body }));
        }
        if let Some(usage) = chunk.get("usage").filter(|usage| !usage.is_null()) {
            self.usage = Some(parse_usage(usage));
        }
        let mut events = Vec::new();
        let choice = match chunk.get("choices") {
            None | Some(Value::Null) => None,
            Some(Value::Array(choices)) => choices.first(),
            Some(_) => return Err(unreadable()),
        };
        let Some(choice) = choice else { return if self.usage.is_some() { self.finish_eof() } else { Ok(events) } };
        if !choice.is_object() || choice.get("index").and_then(Value::as_u64).is_some_and(|n| n != 0) {
            return Err(unreadable());
        }
        if let Some(delta) = choice.get("delta").filter(|delta| !delta.is_null()) {
            if !delta.is_object() {
                return Err(unreadable());
            }
            if let Some(text) = delta.get("content").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                events.extend(self.assembly.text("text-0", text, None)?);
            }
            if let Some(text) = delta.get("reasoning_content").or_else(|| delta.get("reasoning")).and_then(Value::as_str).filter(|text| !text.is_empty()) {
                events.extend(self.assembly.reasoning("reasoning-0", text, None, ReasoningKind::Full, None)?);
            }
            let tools = match delta.get("tool_calls") {
                None | Some(Value::Null) => &[][..],
                Some(Value::Array(tools)) => tools.as_slice(),
                Some(_) => return Err(unreadable()),
            };
            if delta.get("function_call").is_some_and(|call| !call.is_null()) {
                return Err(unreadable());
            }
            for tool in tools {
                let index = tool.get("index").and_then(Value::as_u64).ok_or_else(unreadable)?;
                let (call_id, name) = self.tools.entry(index).or_default();
                if let Some(id) = tool.get("id").and_then(Value::as_str)
                    && call_id != id
                {
                    call_id.push_str(id);
                }
                let function = tool.get("function").unwrap_or(&Value::Null);
                if let Some(called) = function.get("name").and_then(Value::as_str)
                    && name != called
                {
                    name.push_str(called);
                }
                if let Some(fragment) = function.get("arguments").and_then(Value::as_str) {
                    let (call_id, name) = (call_id.clone(), name.clone());
                    events.extend(self.assembly.tool(&format!("tool-{index}"), &call_id, &name, fragment, None)?);
                }
            }
        }
        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
            self.pending_finish = Some(finish_reason(Some(finish)));
            if self.usage.is_some() {
                events.extend(self.finish_eof()?);
            }
        }
        Ok(events)
    }
    /// Old `finish_eof`: a finish seen ends the answer; every tool must have its id and name.
    pub fn finish_eof(&mut self) -> WireResult<Vec<StreamEvent>> {
        let Some(finish) = self.pending_finish.take() else { return Ok(Vec::new()) };
        let mut events = Vec::new();
        for (index, (call_id, name)) in &self.tools {
            if call_id.is_empty() || name.is_empty() {
                return Err(fail(FailureClass::InvalidRequest, "tool call"));
            }
            events.extend(self.assembly.tool(&format!("tool-{index}"), call_id, name, "", None)?);
        }
        // The port reports no usage the provider did not (the old code counted a missing one as zero).
        events.extend(self.assembly.finish(self.usage, finish)?);
        Ok(events)
    }
    /// Old `abort_with_usage`.
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        self.assembly.abort(usage)
    }
}

/// Old `limit.rs` `stream_error_status`: the status an error inside an open stream stands for: its own numeric
/// `code` or `status`, else what its `type` or worded `code` names, else spent credit when its words say so, else a
/// server error.
pub fn stream_error_status(body: &Value) -> u16 {
    let error = body.get("error").unwrap_or(body);
    let numeric = ["code", "status"].into_iter().find_map(|key| {
        let value = error.get(key)?;
        let status = value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())?;
        u16::try_from(status).ok().filter(|status| (400..=599).contains(status))
    });
    let named = ["type", "code"].into_iter().find_map(|key| match error.get(key)?.as_str()? {
        "invalid_request_error" | "not_found_error" => Some(400),
        "authentication_error" => Some(401),
        "billing_error" => Some(402),
        "permission_error" => Some(403),
        "rate_limit_error" => Some(429),
        _ => None,
    });
    numeric.or(named).unwrap_or_else(|| if reads_as(body, &CREDIT_WORDS) { 402 } else { 500 })
}

// ---------------------------------------------------------------------------------------------------------------
// What every wire of this crate shares: a failure with a detail, the request's wire-neutral parameters as JSON, the
// form a reply must have, and the reading of a limit refusal (PORT of `crates/oneiron-model/src/llm/limit.rs`, 316).
// ---------------------------------------------------------------------------------------------------------------

/// A failure of `class` whose detail is `detail`.
pub fn fail(class: FailureClass, detail: &str) -> Failure {
    Failure { detail: detail.to_owned(), ..Failure::of(class) }
}

/// The request's parameters as wire fields (old `wire_params`), each value read as JSON, but the keys in `skip`.
pub fn wire_params(request: &SlotRequest, skip: &[&str]) -> WireResult<serde_json::Map<String, Value>> {
    let mut fields = serde_json::Map::new();
    for (key, text) in request.params.iter().filter(|(key, _)| !skip.contains(&key.as_str())) {
        let value = serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, key))?;
        fields.insert(key.clone(), value);
    }
    Ok(fields)
}

/// The form a reply must have: the request's schema (old `envelope.response_format`), plain text when none.
pub fn response_format(request: &SlotRequest) -> WireResult<ResponseFormat> {
    match &request.schema {
        None => Ok(ResponseFormat::Text),
        Some(schema) => {
            serde_json::from_str::<Value>(schema).map_err(|_| fail(FailureClass::InvalidRequest, "schema"))?;
            Ok(ResponseFormat::JsonSchema { name: "response".into(), schema: schema.clone() })
        }
    }
}

/// The words of a spent quota or a rate limit; a bare "exhausted" is not one (old `LIMIT_WORDS`).
const LIMIT_WORDS: [&str; 9] = ["rate_limit", "rate limit", "usage limit", "quota", "resource_exhausted", "too many requests", "limit reached", "cooling down", "cooldown"];
/// The words of spent prepaid credit (old `CREDIT_WORDS`).
const CREDIT_WORDS: [&str; 9] = ["insufficient_quota", "insufficient quota", "credit balance", "insufficient_credits", "insufficient credits", "out of credits", "billing", "payment required", "top up"];
/// The words of a spent usage window (old `WINDOW_WORDS`).
const WINDOW_WORDS: [&str; 6] = ["usage limit", "usage_limit", "weekly", "daily limit", "monthly", "limit resets"];
/// A wait this long or longer is a spent window, not a rate limit (old `WINDOW_WAIT_SECS`).
const WINDOW_WAIT_SECS: u64 = 15 * 60;
/// The most reset times one refusal contributes (old `MAX_RESET_TIMES`): the ceiling of the scan of the body.
const MAX_RESET_TIMES: usize = 4;

/// Old `is_limit_status`: any 429 or 402, a 400 whose body reads as spent credit, a 403 or a 5xx whose body reads
/// as a limit.
pub fn is_limit_status(status: u16, body: &Value) -> bool {
    status == 429 || status == 402 || (status == 400 && reads_as(body, &CREDIT_WORDS)) || ((status == 403 || status >= 500) && reads_as(body, &LIMIT_WORDS))
}

/// Old `limit_refusal` (OF-305): a 402 or credit words is spent credit, window words or a long wait a spent
/// window, any other a rate limit; with the waits the answer names.
pub fn limit_failure(status: u16, headers: &[(String, String)], body: &Value) -> Failure {
    let retry_after_secs = retry_after_seconds(headers, body);
    let resets_at = reset_times(body);
    let spent = if status == 402 || reads_as(body, &CREDIT_WORDS) {
        Some(SpentKind::Credit)
    } else if reads_as(body, &WINDOW_WORDS) || retry_after_secs.is_some_and(|seconds| seconds >= WINDOW_WAIT_SECS) {
        Some(SpentKind::Window)
    } else {
        None
    };
    let class = if spent.is_some() { FailureClass::QuotaSpent } else { FailureClass::RateLimited };
    Failure { class, retry_after_secs, resets_at, spent, detail: String::new() }
}

/// Old `reads_as`: the error's type, code, status or message names one of `words`; a bare string is its message.
fn reads_as(body: &Value, words: &[&str]) -> bool {
    let error = body.get("error").unwrap_or(body);
    let texts: Vec<&str> = match error {
        Value::String(message) => vec![message.as_str()],
        Value::Object(fields) => ["type", "code", "status", "message"].into_iter().filter_map(|key| fields.get(key).and_then(Value::as_str)).collect(),
        _ => Vec::new(),
    };
    texts.into_iter().any(|text| {
        let text = text.to_ascii_lowercase();
        words.iter().any(|word| text.contains(word))
    })
}

/// Old `retry_after_seconds`: a positive `reset_seconds` of the body, else a `Retry-After` header in seconds, else
/// the error's `retry_after`.
fn retry_after_seconds(headers: &[(String, String)], body: &Value) -> Option<u64> {
    let error = body.get("error");
    let field = |key: &str| error.and_then(|error| error.get(key)).or_else(|| body.get(key)).and_then(Value::as_u64);
    field("reset_seconds")
        .filter(|seconds| *seconds > 0)
        .or_else(|| headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("retry-after")).and_then(|(_, value)| value.trim().parse::<u64>().ok()))
        .or_else(|| error.and_then(|error| error.get("retry_after")).and_then(Value::as_u64))
}

/// Old `reset_times`: each ISO-8601 time with a zone the body names, as Unix seconds in order, at most
/// [`MAX_RESET_TIMES`]. One pass: each start reads at most one time of bounded length.
fn reset_times(body: &Value) -> Vec<u64> {
    let text = body.to_string();
    let bytes = text.as_bytes();
    let (mut times, mut at) = (Vec::new(), 0);
    while at < bytes.len() && times.len() < MAX_RESET_TIMES {
        // A time starts at a number's first digit, never inside a longer one.
        let starts = at == 0 || !bytes[at - 1].is_ascii_digit();
        match iso_time_at(&bytes[at..]).filter(|_| starts) {
            Some((seconds, len)) => {
                times.push(seconds);
                at += len;
            }
            None => at += 1,
        }
    }
    times
}

/// Old `iso_time_at`: `YYYY-MM-DD(T| )HH:MM[:SS[.frac]](Z|±HH[:]MM)`: its Unix seconds and its length; a time
/// before 1970 is not a reset.
fn iso_time_at(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut at = 0;
    let digits = |at: &mut usize, count: usize| -> Option<u32> {
        let run = bytes.get(*at..*at + count)?;
        run.iter().all(u8::is_ascii_digit).then(|| {
            *at += count;
            run.iter().fold(0, |value, digit| value * 10 + u32::from(digit - b'0'))
        })
    };
    let byte = |at: &mut usize, want: u8| (bytes.get(*at) == Some(&want)).then(|| *at += 1);
    let year = digits(&mut at, 4)?;
    byte(&mut at, b'-')?;
    let month = digits(&mut at, 2)?;
    byte(&mut at, b'-')?;
    let day = digits(&mut at, 2)?;
    byte(&mut at, b'T').or_else(|| byte(&mut at, b' '))?;
    let hour = digits(&mut at, 2)?;
    byte(&mut at, b':')?;
    let minute = digits(&mut at, 2)?;
    let mut second = 0;
    if byte(&mut at, b':').is_some() {
        second = digits(&mut at, 2)?;
        if byte(&mut at, b'.').is_some() {
            digits(&mut at, 1)?;
            while digits(&mut at, 1).is_some() {}
        }
    }
    let sign = *bytes.get(at)?;
    at += 1;
    let offset = match sign {
        b'Z' => 0,
        b'+' | b'-' => {
            let hours = digits(&mut at, 2)?;
            let _ = byte(&mut at, b':');
            let minutes = digits(&mut at, 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let seconds = i64::from(hours * 3600 + minutes * 60);
            if sign == b'+' { seconds } else { -seconds }
        }
        _ => return None,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let local = days_from_civil(i64::from(year), month, day) * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    Some((u64::try_from(local - offset).ok()?, at))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * i64::from((month + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    use serde_json::json;

    /// Old `limit.rs` (OF-305): credit, window and rate limit apart, with the waits and resets the answer names.
    #[test]
    fn a_limit_refusal_is_classed_by_its_kind() {
        let spent = limit_failure(402, &[], &json!({}));
        assert_eq!((spent.class, spent.spent), (FailureClass::QuotaSpent, Some(SpentKind::Credit)));
        let window = limit_failure(429, &[("retry-after".into(), "3600".into())], &json!({}));
        assert_eq!((window.class, window.spent, window.retry_after_secs), (FailureClass::QuotaSpent, Some(SpentKind::Window), Some(3600)));
        let rate = limit_failure(429, &[], &json!({ "error": { "message": "resets at 2026-10-19T00:00:00Z" } }));
        assert_eq!((rate.class, rate.resets_at), (FailureClass::RateLimited, vec![1_792_368_000]));
        assert!(!is_limit_status(400, &json!({ "error": { "message": "rate limit" } })));
        assert!(is_limit_status(503, &json!({ "error": { "message": "quota" } })));
        assert!(!is_limit_status(503, &json!({ "error": { "message": "resource exhausted: out of memory" } })));
    }

    /// The scan of a body for reset times stops at its ceiling.
    #[test]
    fn the_reset_scan_stops_at_its_ceiling() {
        let many = (0..10).map(|_| "2026-10-19T00:00:00Z").collect::<Vec<_>>().join(" ");
        assert_eq!(reset_times(&json!(many)).len(), MAX_RESET_TIMES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CallKind, Route};
    use std::collections::BTreeMap;

    fn request(messages: Vec<Message>) -> SlotRequest {
        SlotRequest { kind: CallKind::Generate, model: "chat-stand-in".into(), route: Route { provider: "openai".into(), codec: "openai.chat".into(), host: None, base_path: "/v1".into(), login: None }, messages, tools: Vec::new(), params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: crate::forms::ModelLimits::not_stated(), voice: None }
    }

    /// Old stream: the text, reasoning and tool fragments gather by index; a finish with usage ends the answer; a
    /// tool with no id, a second choice or an error inside the stream fails it.
    #[test]
    fn a_stream_gathers_its_fragments_as_the_old_stream_did() {
        let mut stream = ChatStream::new();
        stream.push_chunk(json!({ "choices": [{ "index": 0, "delta": { "content": "he" } }] })).expect("streams");
        stream.push_chunk(json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "f", "arguments": "{\"a\"" } }] } }] })).expect("streams");
        stream.push_chunk(json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": ":1}" } }] }, "finish_reason": "tool_calls" }] })).expect("streams");
        let events = stream.push_chunk(json!({ "choices": [], "usage": { "prompt_tokens": 3, "completion_tokens": 2 } })).expect("ends");
        let Some(StreamEvent::Done { message, terminal }) = events.last() else { panic!("no end: {events:?}") };
        assert_eq!(message.parts[1], Part::ToolCall { call_id: "c1".into(), name: "f".into(), input: "{\"a\":1}".into(), signature: None });
        assert_eq!(terminal.finish, Finish::ToolCalls);
        assert!(ChatStream::new().push_chunk(json!({ "choices": [{ "index": 1, "delta": {} }] })).is_err());
        assert_eq!(ChatStream::new().push_chunk(json!({ "error": { "code": "rate_limit_error" } })).unwrap_err().class, FailureClass::RateLimited);
        let mut nameless = ChatStream::new();
        nameless.push_chunk(json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "{}" } }] }, "finish_reason": "tool_calls" }] })).expect("streams");
        assert!(nameless.finish_eof().is_err());
    }

    /// One text part is a plain string; a tool message is its result; a schema is `response_format`; an effort of
    /// `none` sends none and drops the reasoning options' effort.
    #[test]
    fn a_request_is_shaped_as_the_old_wire_shaped_it() {
        let mut asked = request(vec![Message { role: Role::User, parts: vec![Part::Text { text: "hello".into(), signature: None }] }, Message { role: Role::Tool, parts: vec![Part::ToolResult { call_id: "call-1".into(), output: "{\"ok\":true}".into(), is_error: false }] }]);
        asked.schema = Some("{\"type\":\"object\"}".into());
        asked.params.insert("reasoning_effort".into(), "\"none\"".into());
        asked.provider_options.insert("openai".into(), "{\"reasoning\":{\"effort\":\"high\"}}".into());
        let body: Value = serde_json::from_slice(&build_request(&asked, &ModelLimits::not_stated(), false).expect("builds").body).expect("JSON");
        assert_eq!(body["messages"][0], json!({ "role": "user", "content": "hello" }));
        assert_eq!(body["messages"][1], json!({ "role": "tool", "tool_call_id": "call-1", "content": "{\"ok\":true}" }));
        assert_eq!(body["response_format"]["json_schema"]["name"], json!("oneiron_response"));
        assert!(body.get("reasoning_effort").is_none() && body.get("reasoning").is_none());
        asked.provider_options.insert("openai".into(), "{\"parallel_tool_calls\":1}".into());
        assert!(build_request(&asked, &ModelLimits::not_stated(), false).is_err());
    }

    /// A reply with no finish reason is not a stop; a legacy function call fails the decode; arguments that are
    /// not JSON stay one JSON string; reasoning tokens come out of the text.
    #[test]
    fn a_reply_reads_as_the_old_wire_read_it() {
        let reply = json!({ "choices": [{ "message": { "content": "hi", "tool_calls": [{ "id": "c", "function": { "name": "f", "arguments": "not json" } }] } }], "usage": { "prompt_tokens": 9, "completion_tokens": 5, "completion_tokens_details": { "reasoning_tokens": 2 } } });
        let (parts, terminal) = parse_response(&reply, 2048).expect("decodes");
        assert_eq!(terminal.finish, Finish::Other { name: "unreported".into() });
        assert_eq!(parts[1], Part::ToolCall { call_id: "c".into(), name: "f".into(), input: "\"not json\"".into(), signature: None });
        assert_eq!(terminal.usage.expect("usage").output.text, 3);
        assert!(parse_response(&json!({ "choices": [{ "message": { "content": "hi", "function_call": { "name": "f" } } }] }), 2048).is_err());
        assert_eq!(parse_response(&json!({ "choices": [{ "message": {}, "finish_reason": "content_filter" }] }), 2048).unwrap_err().class, FailureClass::ContentFiltered);
    }

    /// A status is classed as the old wire classed it; a 400's detail is the code, never the message.
    #[test]
    fn a_status_is_classed_as_the_old_wire_classed_it() {
        let class = |status: u16, body: &str| classify_status(WireReply { status, headers: &[], body: body.as_bytes() });
        assert_eq!(class(400, "{\"error\":{\"code\":\"content_filter\"}}").class, FailureClass::ContentFiltered);
        let context = class(400, "{\"error\":{\"code\":\"context_length_exceeded\",\"message\":\"secret words\"}}");
        assert_eq!((context.class, context.detail.as_str()), (FailureClass::ContextExceeded, "context_length_exceeded"));
        assert_eq!(class(429, "{}").class, FailureClass::RateLimited);
        assert_eq!(class(409, "{}").class, FailureClass::InvalidRequest);
        assert_eq!(class(502, "{}").class, FailureClass::ServerError);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The one assembly of a streamed answer every stream codec writes through: PORT of the old
// `crates/oneiron-model/src/llm/assembly.rs` `StreamAssembly`. Tool JSON is read only when its part closes.
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Pending {
    Text { text: String, signature: Option<String> },
    Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    Tool { call_id: String, name: String, json: String, signature: Option<String> },
}

/// Old `StreamAssembly`: the parts open and closed by id, in the order they opened, and whether the answer ended.
#[derive(Clone, Debug, Default)]
pub struct Assembly {
    pending: std::collections::BTreeMap<String, Pending>,
    completed: std::collections::BTreeMap<String, Part>,
    order: Vec<String>,
    done: bool,
}

impl Assembly {
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// A part id opens once.
    fn start(&mut self, id: &str, part: Pending) -> WireResult<()> {
        if self.done || self.pending.contains_key(id) || self.completed.contains_key(id) {
            return Err(fail(FailureClass::InvalidRequest, "part id"));
        }
        self.order.push(id.to_owned());
        self.pending.insert(id.to_owned(), part);
        Ok(())
    }

    /// Old `text_with_signature`.
    pub fn text(&mut self, id: &str, text: &str, signature: Option<String>) -> WireResult<Vec<StreamEvent>> {
        let mut events = Vec::new();
        if !self.pending.contains_key(id) {
            self.start(id, Pending::Text { text: String::new(), signature: None })?;
            events.push(StreamEvent::TextStart { part_id: id.into() });
        }
        let Some(Pending::Text { text: value, signature: stored }) = self.pending.get_mut(id) else { return Err(fail(FailureClass::InvalidRequest, "part kind")) };
        if signature.is_some() {
            *stored = signature;
        }
        if !text.is_empty() {
            value.push_str(text);
            events.push(StreamEvent::TextDelta { part_id: id.into(), text: text.into() });
        }
        Ok(events)
    }

    /// Old `reasoning_with_kind`: a part's kind and data do not change once it opened.
    pub fn reasoning(&mut self, id: &str, text: &str, signature: Option<String>, kind: ReasoningKind, data: Option<String>) -> WireResult<Vec<StreamEvent>> {
        let mut events = Vec::new();
        if !self.pending.contains_key(id) {
            self.start(id, Pending::Reasoning { text: String::new(), signature: signature.clone(), kind, data: data.clone() })?;
            events.push(StreamEvent::ReasoningStart { part_id: id.into(), signature: signature.clone(), kind, data: data.clone() });
        }
        let Some(Pending::Reasoning { text: value, signature: stored, kind: stored_kind, data: stored_data }) = self.pending.get_mut(id) else { return Err(fail(FailureClass::InvalidRequest, "part kind")) };
        if *stored_kind != kind || *stored_data != data {
            return Err(fail(FailureClass::InvalidRequest, "part kind"));
        }
        if signature.is_some() {
            *stored = signature;
        }
        if !text.is_empty() {
            value.push_str(text);
            events.push(StreamEvent::ReasoningDelta { part_id: id.into(), text: text.into() });
        }
        Ok(events)
    }

    /// Old `tool_with_signature`: a fragment of the call's JSON input.
    pub fn tool(&mut self, id: &str, call_id: &str, name: &str, fragment: &str, signature: Option<String>) -> WireResult<Vec<StreamEvent>> {
        let mut events = Vec::new();
        if !self.pending.contains_key(id) {
            self.start(id, Pending::Tool { call_id: call_id.into(), name: name.into(), json: String::new(), signature: None })?;
            events.push(StreamEvent::ToolCallStart { part_id: id.into(), call_id: call_id.into(), name: name.into() });
        }
        let Some(Pending::Tool { json, signature: stored, .. }) = self.pending.get_mut(id) else { return Err(fail(FailureClass::InvalidRequest, "part kind")) };
        if signature.is_some() {
            *stored = signature;
        }
        if !fragment.is_empty() {
            json.push_str(fragment);
            events.push(StreamEvent::ToolCallDelta { part_id: id.into(), input_fragment: fragment.into() });
        }
        Ok(events)
    }

    /// Old `end`: the part closes; a tool's JSON must read (an empty one is `{}`).
    pub fn end(&mut self, id: &str) -> WireResult<StreamEvent> {
        let part = self.pending.remove(id).ok_or_else(|| fail(FailureClass::InvalidRequest, "part id"))?;
        let (part, event) = match part {
            Pending::Text { text, signature } => (Part::Text { text, signature: signature.clone() }, StreamEvent::TextEnd { part_id: id.into(), signature }),
            Pending::Reasoning { text, signature, kind, data } => (Part::Reasoning { text, signature: signature.clone(), kind, data }, StreamEvent::ReasoningEnd { part_id: id.into(), signature }),
            Pending::Tool { call_id, name, json, signature } => {
                let input = if json.trim().is_empty() { "{}".to_owned() } else { serde_json::from_str::<Value>(&json).map_err(|_| fail(FailureClass::InvalidRequest, "tool input"))?.to_string() };
                (Part::ToolCall { call_id: call_id.clone(), name: name.clone(), input: input.clone(), signature: signature.clone() }, StreamEvent::ToolCallEnd { part_id: id.into(), call_id, name, input, signature })
            }
        };
        self.completed.insert(id.to_owned(), part);
        Ok(event)
    }

    fn content(&self) -> Vec<Part> {
        self.order.iter().filter_map(|id| self.completed.get(id).cloned()).collect()
    }

    /// Old `finish`: every open part closes in order; an answer of no words is `empty` (`content_filtered` when the
    /// provider said so); else one `Done`.
    pub fn finish(&mut self, usage: Option<Usage>, finish: Finish) -> WireResult<Vec<StreamEvent>> {
        if self.done {
            return Ok(Vec::new());
        }
        let mut events = Vec::new();
        for id in self.order.clone() {
            if self.pending.contains_key(&id) {
                events.push(self.end(&id)?);
            }
        }
        let parts = self.content();
        let blank = parts.iter().all(|part| match part {
            Part::Text { text, signature } => text.is_empty() && signature.is_none(),
            Part::Reasoning { text, signature, data, .. } => text.is_empty() && signature.is_none() && data.is_none(),
            _ => false,
        });
        if blank {
            return Err(Failure::of(if finish == Finish::ContentFiltered { FailureClass::ContentFiltered } else { FailureClass::Empty }));
        }
        self.done = true;
        events.push(StreamEvent::Done { message: Message { role: Role::Assistant, parts }, terminal: Terminal { finish, usage, model_answered: None } });
        Ok(events)
    }

    /// Old `abort`: open words close, an open tool is never promoted into executable content; `Cancelled`.
    pub fn abort(&mut self, usage: Usage) -> Vec<StreamEvent> {
        if self.done {
            return Vec::new();
        }
        let mut events = Vec::new();
        for id in self.order.clone() {
            if matches!(self.pending.get(&id), Some(Pending::Text { .. } | Pending::Reasoning { .. }))
                && let Ok(event) = self.end(&id)
            {
                events.push(event);
            }
        }
        self.pending.clear();
        self.done = true;
        events.push(StreamEvent::Done { message: Message { role: Role::Assistant, parts: self.content() }, terminal: Terminal { finish: Finish::Cancelled, usage: Some(usage), model_answered: None } });
        events
    }
}
