// PORTED FROM crates/oneiron-llm/src/openai_compat/wire.rs @ fc850abbb26
//! The chat completions codec. PORT of `crates/oneiron-llm/src/openai_compat/wire.rs` (583), `openai_compat/stream.rs`
//! (263, the accumulator; its `Stream` over the transport is not carried) and `openai_compat/options.rs` (84). Values
//! in, values out. Below it, what every wire of this crate shares.

use crate::capabilities::admit;
use crate::forms::{Failure, FailureClass, Finish, ImageContent, InputUsage, Message, ModelLimits, OutputUsage, Part, ReasoningKind, ResponseFormat, Role, SlotRequest, Served, StreamEvent, Terminal, Usage, WireReply, WireRequest, WireResult};
use crate::wire_common::{
    Assembly, apply_output_cap_with_options, fail, is_limit_status, limit_failure,
    response_format, stream_error_status, wire_params,
};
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
/// the prefill `prefix` mark and the unversioned path; a local model's `chat_template_kwargs` for the effort (the
/// port's request names no locality). The usage is bound to the model asked by the offering pack (old FIX 8314):
/// this codec reports the provider's echo apart, as `model_answered`, and binds nothing to it.
// NAMES[model-routing]: the port's limits say `prefill` (the model continues a last assistant message), but the old
// flag `"prefix": true` was written only for a row whose metadata said `prefill_wire = prefix` (FIX 3187), and the
// port carries no such choice: a last assistant message is sent as it is and the flag is written for no provider.
// Without an input still: the solo flag, the unversioned chat path, a local model's `chat_template_kwargs`.
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, stream: bool) -> WireResult<WireRequest> {
    let options = ChatOptions::from_request(request)?;
    let format = response_format(request)?;
    admit(request, limits, &format, options.requires_reasoning(), stream, audio_format)?;
    let mut body = wire_params(request, &["reasoning_effort"])?;
    // NAMES[model-routing]: the old provider row named the spelling its endpoint reads (`output_limit_field`:
    // `max_tokens` or `max_completion_tokens`); the port's request carries no such choice, so `max_tokens` is written.
    apply_output_cap_with_options(
        &mut body,
        options.to_wire_fields(),
        "max_tokens",
        limits,
        None,
    );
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
        messages.push(wire_message(message, limits.reasoning_history)?);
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
/// is a plain string. With `reasoning_history` (the offer's model takes its reasoning back), an assistant
/// message's full reasoning goes, in order and joined as it is, into `reasoning_content` and not into its content;
/// its signatures are not sent. Otherwise reasoning is text content, as every other message's is.
fn wire_message(message: &Message, reasoning_history: bool) -> WireResult<Value> {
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
    let apart = reasoning_history && message.role == Role::Assistant;
    let mut reasoning: Option<String> = None;
    for part in &message.parts {
        match part {
            Part::Reasoning { text, kind: ReasoningKind::Full, .. } if apart => reasoning.get_or_insert_with(String::new).push_str(text),
            Part::Reasoning { kind: ReasoningKind::Summary | ReasoningKind::Encrypted | ReasoningKind::Count, .. } => {}
            Part::Text { text, .. } | Part::Reasoning { text, .. } => content.push(json!({ "type": "text", "text": text })),
            Part::Image { media_type, image } => {
                let url = match image {
                    ImageContent::Base64 { data } => format!("data:{media_type};base64,{data}"),
                    ImageContent::Url { url } => url.clone(),
                };
                content.push(json!({ "type": "image_url", "image_url": { "url": url } }));
            }
            Part::Audio { media_type, data } => {
                let format = audio_format(media_type).expect("admitted audio format");
                content.push(json!({
                    "type": "input_audio",
                    "input_audio": { "data": data, "format": format }
                }));
            }
            Part::ToolCall { call_id, name, input, .. } => tool_calls.push(json!({ "id": call_id, "type": "function", "function": { "name": name, "arguments": input } })),
            Part::ToolResult { output, .. } => content.push(json!({ "type": "text", "text": output })),
            Part::Vector { .. } | Part::Score { .. } | Part::ImageMask { .. } => return Err(fail(FailureClass::InvalidRequest, "part")),
        }
    }
    let mut object = serde_json::Map::new();
    object.insert("role".into(), json!(role));
    let single = (content.len() == 1).then(|| content[0].get("text").and_then(Value::as_str).map(str::to_owned)).flatten();
    object.insert("content".into(), single.map_or(Value::Array(content), Value::String));
    if let Some(reasoning) = reasoning {
        object.insert("reasoning_content".into(), Value::String(reasoning));
    }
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
        Some(other) => Finish::of_provider(other),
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
    let usage = reported_usage(body);
    let model_answered = body.get("model").and_then(Value::as_str).map(str::to_owned);
    Ok((parts, Terminal { finish, usage, model_answered, partial: None }))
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

fn reported_usage(body: &Value) -> Option<Usage> {
    body.get("usage")
        .filter(|usage| !usage.is_null())
        .map(parse_usage)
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
    model_answered: Option<String>,
    pending_finish: Option<Finish>,
}

impl ChatStream {
    pub fn new() -> ChatStream {
        ChatStream::default()
    }
    /// Old `push_chunk`: an error inside the stream is classed by the status it stands for; choices, a choice, a
    /// delta or tool calls of a shape this reader cannot walk, a choice other than the first, or a legacy
    /// `function_call` fail the decode.
    pub fn push_chunk(&mut self, mut chunk: Value) -> WireResult<Vec<StreamEvent>> {
        if self.assembly.is_done() {
            return Ok(Vec::new());
        }
        let unreadable = || fail(FailureClass::InvalidRequest, "chunk");
        if chunk.get("error").is_some_and(|error| error.is_object() || error.is_string()) {
            let body = serde_json::to_vec(&chunk).expect("JSON values encode");
            return Err(classify_status(WireReply { status: stream_error_status(&chunk), headers: &[], body: &body }));
        }
        self.usage = reported_usage(&chunk).or(self.usage);
        if let Some(Value::String(model)) = chunk.get_mut("model") {
            self.model_answered = Some(std::mem::take(model));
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
                // The header is lent, not copied for each fragment; the assembly refuses a call whose id or name
                // is no longer the one its part opened with.
                if let Some(fragment) = function.get("arguments").and_then(Value::as_str) {
                    events.extend(self.assembly.tool(&format!("tool-{index}"), call_id, name, fragment, None)?);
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
        if let Some(StreamEvent::Done { message, terminal }) = events.last_mut() {
            terminal.model_answered = self.model_answered.take();
            // Deltas can open reasoning first. Match parse_response without reordering tools.
            message.parts.sort_by_key(|part| match part {
                Part::Text { .. } => 0,
                Part::Reasoning { .. } => 1,
                _ => 2,
            });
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
    use crate::forms::{CallKind, Route, limits_not_stated};
    use std::collections::BTreeMap;

    fn request(messages: Vec<Message>) -> SlotRequest {
        SlotRequest { kind: CallKind::Generate, model: "chat-stand-in".into(), route: Route { provider: "openai".into(), codec: "openai.chat".into(), host: None, base_path: "/v1".into(), login: None }, messages, tools: Vec::new(), params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: limits_not_stated(), voice: None, raw_controls: Vec::new() }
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
        let body: Value = serde_json::from_slice(
            &build_request(&asked, &limits_not_stated(), false)
                .expect("builds")
                .body,
        )
        .expect("JSON");
        assert_eq!(body["messages"][0], json!({ "role": "user", "content": "hello" }));
        assert_eq!(body["messages"][1], json!({ "role": "tool", "tool_call_id": "call-1", "content": "{\"ok\":true}" }));
        assert_eq!(body["response_format"]["json_schema"]["name"], json!("oneiron_response"));
        assert!(body.get("reasoning_effort").is_none() && body.get("reasoning").is_none());
        asked.provider_options.insert("openai".into(), "{\"parallel_tool_calls\":1}".into());
        assert!(build_request(&asked, &limits_not_stated(), false).is_err());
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

    /// Old `openai_message` (`crates/oneiron-llm/src/openai_compat/wire.rs`): only an offer whose model takes its
    /// reasoning history gets an assistant message's full reasoning apart, joined, as `reasoning_content`;
    /// otherwise it is text content, as in every other message.
    #[test]
    fn an_assistants_full_reasoning_goes_apart_as_reasoning_content_only_when_the_model_takes_its_history() {
        let turn = Message { role: Role::Assistant, parts: vec![
            Part::Reasoning { text: "think ".into(), signature: Some("s".into()), kind: ReasoningKind::Full, data: None },
            Part::Reasoning { text: "twice".into(), signature: None, kind: ReasoningKind::Full, data: None },
            Part::Text { text: "answer".into(), signature: None },
        ] };
        let user = Message { role: Role::User, parts: vec![Part::Reasoning { text: "aside".into(), signature: None, kind: ReasoningKind::Full, data: None }] };
        let built = |history: bool| {
            let limits = ModelLimits { reasoning_history: history, ..limits_not_stated() };
            let body: Value = serde_json::from_slice(&build_request(&request(vec![user.clone(), turn.clone()]), &limits, false).unwrap().body).unwrap();
            body["messages"].clone()
        };
        let apart = built(true);
        assert_eq!((apart[1]["reasoning_content"].clone(), apart[1]["content"].clone()), (json!("think twice"), json!("answer")));
        assert_eq!((apart[0].get("reasoning_content"), apart[0]["content"].clone()), (None, json!("aside")), "a user's message keeps it as content");
        let inline = built(false);
        assert_eq!(inline[1].get("reasoning_content"), None);
        assert_eq!(inline[1]["content"], json!([{ "type": "text", "text": "think " }, { "type": "text", "text": "twice" }, { "type": "text", "text": "answer" }]));
    }
}
