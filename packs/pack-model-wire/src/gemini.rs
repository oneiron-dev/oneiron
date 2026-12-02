// PORTED FROM crates/oneiron-llm/src/gemini/wire.rs @ fc850abbb26
//! The Gemini codec. PORT of `crates/oneiron-llm/src/gemini/wire.rs` (241) and `gemini/stream.rs` (282, the
//! accumulator; its `Stream` over the transport is not carried), with the cases of `gemini/tests.rs` (218). The
//! whole answer is read through the stream's accumulator, as the old `parse_response` did.

use crate::capabilities::admit;
use crate::wire_common::{Assembly, apply_output_cap, fail, limit_failure, response_format, wire_params};
use crate::forms::{Failure, FailureClass, Finish, ImageContent, InputUsage, ModelLimits, OutputUsage, Part, ReasoningKind, ResponseFormat, Role, SlotRequest, Served, SpentKind, StreamEvent, Usage, WireReply, WireRequest, WireResult};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The thinking controls a `none` effort strips (old `build_request`).
const THINKING_KEYS: [&str; 8] = ["thinkingConfig", "thinking_config", "thinkingBudget", "thinkingLevel", "reasoning_effort", "reasoning", "thinking", "output_config"];

/// Old `build_request`: `/models/<model>:generateContent` (or `:streamGenerateContent` with `alt=sse`) after the
/// base path. An effort other than `none` is refused (no Gemini control maps to it); `none` strips the thinking
/// controls, and a nested `generationConfig` that names one is refused.
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, stream: bool) -> WireResult<WireRequest> {
    let format = response_format(request)?;
    // Gemini takes any audio type inline.
    admit(request, limits, &format, false, stream, |_| Some("inline"))?;
    let none = match request.params.get("reasoning_effort") {
        None => false,
        Some(text) if serde_json::from_str::<Value>(text).ok().as_ref().and_then(Value::as_str) == Some("none") => true,
        Some(_) => return Err(fail(FailureClass::InvalidRequest, "reasoning_effort")),
    };
    let calls: BTreeMap<&str, &str> = request
        .messages
        .iter()
        .flat_map(|message| &message.parts)
        .filter_map(|part| match part {
            Part::ToolCall { call_id, name, .. } => Some((call_id.as_str(), name.as_str())),
            _ => None,
        })
        .collect();
    let (mut contents, mut system) = (Vec::new(), Vec::new());
    for message in &request.messages {
        let mut parts = Vec::new();
        for part in &message.parts {
            if let Some(value) = encode_part(part, &calls)? {
                parts.push(value);
            }
        }
        if message.role == Role::System {
            system.extend(parts);
        } else {
            contents.push(json!({ "role": if message.role == Role::Assistant { "model" } else { "user" }, "parts": parts }));
        }
    }
    let mut generation = serde_json::Map::new();
    let mut params = wire_params(request, &["reasoning_effort"])?;
    apply_output_cap(&mut params, "maxOutputTokens", limits, None);
    for (name, value) in params {
        let wire_name = match name.as_str() {
            "top_p" => "topP",
            "top_k" => "topK",
            "presence_penalty" => "presencePenalty",
            "frequency_penalty" => "frequencyPenalty",
            other => other,
        };
        generation.insert(wire_name.into(), value);
    }
    if none {
        if generation.get("generationConfig").is_some_and(|value| value.as_object().is_none_or(|fields| THINKING_KEYS.iter().any(|key| fields.contains_key(*key)))) {
            return Err(fail(FailureClass::InvalidRequest, "generationConfig"));
        }
        for key in THINKING_KEYS {
            generation.remove(key);
        }
    }
    if let ResponseFormat::JsonSchema { schema, .. } = &format {
        generation.insert("responseMimeType".into(), json!("application/json"));
        generation.insert("responseJsonSchema".into(), serde_json::from_str(schema).map_err(|_| fail(FailureClass::InvalidRequest, "schema"))?);
    }
    let mut body = json!({ "contents": contents, "generationConfig": generation });
    if !system.is_empty() {
        body["systemInstruction"] = json!({ "parts": system });
    }
    if !request.tools.is_empty() {
        let mut declarations = Vec::with_capacity(request.tools.len());
        for tool in &request.tools {
            let schema: Value = serde_json::from_str(&tool.input_schema).map_err(|_| fail(FailureClass::InvalidRequest, "tool schema"))?;
            declarations.push(json!({ "name": tool.name, "description": tool.description, "parametersJsonSchema": schema }));
        }
        body["tools"] = json!([{ "functionDeclarations": declarations }]);
    }
    if let Some(text) = request.provider_options.get("gemini") {
        let options: Value = serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, "gemini options"))?;
        for (name, value) in options.as_object().ok_or_else(|| fail(FailureClass::InvalidRequest, "gemini options"))? {
            if !matches!(name.as_str(), "safetySettings" | "toolConfig" | "cachedContent") {
                return Err(fail(FailureClass::InvalidRequest, "gemini options"));
            }
            body[name] = value.clone();
        }
    }
    let model = crate::media::gemini_wire_model(&request.model)?;
    let (path, query) = if stream { (format!("/models/{model}:streamGenerateContent"), vec![("alt".to_owned(), "sse".to_owned())]) } else { (format!("/models/{model}:generateContent"), Vec::new()) };
    Ok(WireRequest { method: "POST".into(), path, query, headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(&body).expect("JSON values encode") })
}

/// Old `encode_part`: a tool result names the call it answers, which must be in the request.
fn encode_part(part: &Part, calls: &BTreeMap<&str, &str>) -> WireResult<Option<Value>> {
    let signed = |mut value: Value, signature: &Option<String>| {
        if let Some(signature) = signature {
            value["thoughtSignature"] = json!(signature);
        }
        value
    };
    Ok(match part {
        Part::Text { text, signature } => Some(signed(json!({ "text": text }), signature)),
        Part::Reasoning { text, signature, kind: ReasoningKind::Full, .. } => Some(signed(json!({ "text": text, "thought": true }), signature)),
        Part::Reasoning { .. } => None,
        Part::ToolCall { call_id, name, input, signature } => {
            let args: Value = serde_json::from_str(input).map_err(|_| fail(FailureClass::InvalidRequest, "tool input"))?;
            Some(signed(json!({ "functionCall": { "id": call_id, "name": name, "args": args } }), signature))
        }
        Part::ToolResult { call_id, output, is_error } => {
            let name = calls.get(call_id.as_str()).ok_or_else(|| fail(FailureClass::InvalidRequest, "tool result"))?;
            let output: Value = serde_json::from_str(output).map_err(|_| fail(FailureClass::InvalidRequest, "tool output"))?;
            Some(json!({ "functionResponse": { "id": call_id, "name": name, "response": { "output": output, "is_error": is_error } } }))
        }
        Part::Image { media_type, image: ImageContent::Base64 { data } } | Part::Audio { media_type, data } => Some(json!({ "inlineData": { "mimeType": media_type, "data": data } })),
        Part::Image { media_type, image: ImageContent::Url { url } } => Some(json!({ "fileData": { "mimeType": media_type, "fileUri": url } })),
        Part::Vector { .. } | Part::Score { .. } | Part::ImageMask { .. } => return Err(fail(FailureClass::InvalidRequest, "part")),
    })
}

/// Old `parse_response`: the whole answer through a fresh accumulator; its `Done` is the answer.
pub fn parse_response(body: Value) -> WireResult<Served> {
    let model_answered = body.get("modelVersion").and_then(Value::as_str).map(str::to_owned);
    let events = GeminiStream::new().push(body)?;
    events
        .into_iter()
        .find_map(|event| match event {
            StreamEvent::Done { message, mut terminal } => {
                terminal.model_answered = model_answered.clone();
                Some((message.parts, terminal))
            }
            _ => None,
        })
        .ok_or_else(|| Failure::of(FailureClass::Empty))
}

/// Old `classify_status`: spent prepaid credit (a 402 or `BUDGET_EXCEEDED`, OF-305) parks the offer; a 429 is a
/// limit read with the reply's headers (the old call passed none).
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    let body: Value = serde_json::from_slice(reply.body).unwrap_or(Value::Null);
    if reply.status == 402 || body.pointer("/error/status").and_then(Value::as_str) == Some("BUDGET_EXCEEDED") {
        return Failure { spent: Some(SpentKind::Credit), ..Failure::of(FailureClass::QuotaSpent) };
    }
    match reply.status {
        401 | 403 => Failure::of(FailureClass::Auth),
        408 | 504 => Failure::of(FailureClass::Timeout),
        429 => limit_failure(429, reply.headers, &body),
        500..=599 => Failure::of(FailureClass::ServerError),
        _ => Failure::of(FailureClass::InvalidRequest),
    }
}

/// The fields of a Gemini part that each hold its one piece of data (old `PART_DATA`).
const PART_DATA: [&str; 7] = ["text", "inlineData", "fileData", "functionCall", "functionResponse", "executableCode", "codeExecutionResult"];

/// Old `stream.rs` `GeminiAccumulator`.
#[derive(Debug, Default)]
pub struct GeminiStream {
    assembly: Assembly,
    usage: Option<Usage>,
    tool_seq: usize,
    part_seq: usize,
    active_text: Option<(String, bool)>,
}

impl GeminiStream {
    pub fn new() -> GeminiStream {
        GeminiStream::default()
    }
    /// Old `push`. F14 H122: candidates, a candidate, content or parts of a shape this reader cannot walk, and a
    /// part holding a second piece of data beside its text, fail the decode rather than read as none.
    pub fn push(&mut self, chunk: Value) -> WireResult<Vec<StreamEvent>> {
        if self.assembly.is_done() {
            return Ok(Vec::new());
        }
        let unreadable = || fail(FailureClass::InvalidRequest, "candidate");
        if let Some(usage) = chunk.get("usageMetadata") {
            let count = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
            let (text, reasoning) = (count("candidatesTokenCount"), count("thoughtsTokenCount"));
            self.usage = Some(Usage { input: InputUsage { total: count("promptTokenCount"), cache_read: count("cachedContentTokenCount"), cache_write: 0 }, output: OutputUsage { total: text.saturating_add(reasoning), text, reasoning } });
        }
        let candidate = match chunk.get("candidates") {
            None | Some(Value::Null) => None,
            Some(Value::Array(candidates)) => candidates.first(),
            Some(_) => return Err(unreadable()),
        };
        let Some(candidate) = candidate else {
            if chunk.pointer("/promptFeedback/blockReason").is_some() {
                return Err(Failure::of(FailureClass::ContentFiltered));
            }
            return Ok(Vec::new());
        };
        if !candidate.is_object() {
            return Err(unreadable());
        }
        let mut events = Vec::new();
        let parts = match candidate.get("content") {
            None | Some(Value::Null) => None,
            Some(Value::Object(content)) => match content.get("parts") {
                None | Some(Value::Null) => None,
                Some(Value::Array(parts)) => Some(parts),
                Some(_) => return Err(unreadable()),
            },
            Some(_) => return Err(unreadable()),
        };
        let mut seen_text = false;
        for part in parts.into_iter().flatten() {
            if PART_DATA.iter().filter(|field| part.get(**field).is_some_and(|value| !value.is_null())).count() > 1 {
                return Err(unreadable());
            }
            let signature = part.get("thoughtSignature").and_then(Value::as_str).map(str::to_owned);
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if seen_text {
                    self.end_text(&mut events)?;
                }
                seen_text = true;
                let reasoning = part.get("thought").and_then(Value::as_bool) == Some(true);
                let part_id = self.text_part(reasoning, &mut events)?;
                events.extend(if reasoning { self.assembly.reasoning(&part_id, text, signature, ReasoningKind::Full, None)? } else { self.assembly.text(&part_id, text, signature)? });
            } else if let Some(call) = part.get("functionCall") {
                self.end_text(&mut events)?;
                let name = call.get("name").and_then(Value::as_str).ok_or_else(unreadable)?;
                let id = call.get("id").and_then(Value::as_str).map_or_else(|| format!("call-{}", self.tool_seq), str::to_owned);
                self.tool_seq += 1;
                let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
                let part_id = format!("tool-{id}");
                events.extend(self.assembly.tool(&part_id, &id, name, &args.to_string(), signature)?);
                events.push(self.assembly.end(&part_id)?);
            } else if part.as_object().is_some_and(|fields| fields.len() == 1) && signature.is_some() {
                // A standalone signature keeps its own place, given to no earlier part.
                self.end_text(&mut events)?;
                let part_id = self.text_part(true, &mut events)?;
                events.extend(self.assembly.reasoning(&part_id, "", signature, ReasoningKind::Full, None)?);
                self.end_text(&mut events)?;
            } else {
                return Err(unreadable());
            }
        }
        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            let finish = match reason {
                "STOP" if self.tool_seq > 0 => Finish::ToolCalls,
                "STOP" => Finish::Stop,
                "MAX_TOKENS" => Finish::Length,
                "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" => Finish::ContentFiltered,
                other => Finish::of_provider(other),
            };
            // The port reports no usage the provider did not (the old code counted a missing one as zero).
            events.extend(self.assembly.finish(self.usage, finish)?);
        }
        Ok(events)
    }

    fn text_part(&mut self, reasoning: bool, events: &mut Vec<StreamEvent>) -> WireResult<String> {
        if let Some((id, kind)) = &self.active_text
            && *kind == reasoning
        {
            return Ok(id.clone());
        }
        self.end_text(events)?;
        let id = format!("part-{}", self.part_seq);
        self.part_seq += 1;
        self.active_text = Some((id.clone(), reasoning));
        Ok(id)
    }

    fn end_text(&mut self, events: &mut Vec<StreamEvent>) -> WireResult<()> {
        if let Some((id, _)) = self.active_text.take() {
            events.push(self.assembly.end(&id)?);
        }
        Ok(())
    }

    /// Old `abort`.
    pub fn abort(&mut self, usage: Usage) -> Vec<StreamEvent> {
        self.assembly.abort(usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CallKind, Message, Route};

    /// Old test F14 H122 (rounds 7 to 9): a function call beside text, or content of a shape the reader cannot
    /// walk, never decodes as a finished, tool-free answer; a signed text part, a lone call and a final chunk with
    /// no content still decode.
    #[test]
    fn a_function_call_beside_text_never_decodes_as_a_finished_answer() {
        let allow = "{\"violation\":0,\"policy_category\":null}";
        let reply = |part: Value| json!({ "candidates": [{ "content": { "role": "model", "parts": [part] }, "finishReason": "STOP" }] });
        for part in [json!({ "text": allow, "functionCall": { "name": "check_policy", "args": {} } }), json!({ "text": allow, "functionCall": { "args": {} } }), json!({ "text": allow, "executableCode": { "language": "PYTHON", "code": "print(1)" } })] {
            assert!(parse_response(reply(part.clone())).is_err(), "{part}");
            assert!(GeminiStream::new().push(reply(part.clone())).is_err(), "{part}");
        }
        let opened = || {
            let mut stream = GeminiStream::new();
            stream.push(json!({ "candidates": [{ "content": { "role": "model", "parts": [{ "text": allow }] } }] })).expect("the answer's text streams");
            stream
        };
        for content in [json!({ "role": "model", "parts": { "functionCall": { "name": "check_policy", "args": {} } } }), json!({ "role": "model", "parts": "functionCall" }), json!([{ "parts": [{ "functionCall": { "name": "check_policy", "args": {} } }] }])] {
            assert!(opened().push(json!({ "candidates": [{ "content": content, "finishReason": "STOP" }] })).is_err(), "{content}");
        }
        let call = json!({ "role": "model", "parts": [{ "functionCall": { "name": "check_policy", "args": {} } }] });
        for chunk in [json!({ "candidates": { "content": call } }), json!({ "candidates": [[{ "content": call }]] })] {
            assert!(opened().push(chunk.clone()).is_err(), "{chunk}");
        }
        assert_eq!(parse_response(reply(json!({ "text": allow, "thoughtSignature": "signature" }))).expect("decodes").1.finish, Finish::Stop);
        assert_eq!(parse_response(reply(json!({ "functionCall": { "name": "check_policy", "args": {} } }))).expect("decodes").1.finish, Finish::ToolCalls);
        opened().push(json!({ "candidates": [{ "finishReason": "STOP" }] })).expect("a final chunk with no content finishes the answer");
    }

    /// Old test (H90, the parameters part): wire-neutral parameters take Gemini's names; an effort other than
    /// `none` is refused; a tool result must answer a call in the request; the path is after the base path.
    #[test]
    fn a_request_is_shaped_as_the_old_wire_shaped_it() {
        let mut request = SlotRequest {
            kind: CallKind::Generate,
            model: "gemini-stand-in".into(),
            route: Route { provider: "gemini".into(), codec: "gemini.generate".into(), host: None, base_path: "/v1beta".into(), login: None },
            messages: vec![Message { role: Role::User, parts: vec![Part::Text { text: "hello".into(), signature: None }] }],
            tools: Vec::new(),
            params: BTreeMap::from([("max_output_tokens".to_owned(), "64".to_owned())]),
            provider_options: BTreeMap::new(),
            schema: None,
            deadline: None, limits: crate::forms::ModelLimits::not_stated(), voice: None, raw_controls: Vec::new(),
        };
        let built = build_request(&request, &ModelLimits::not_stated(), false).expect("builds");
        assert_eq!(built.path, "/models/gemini-stand-in:generateContent");
        let body: Value = serde_json::from_slice(&built.body).expect("JSON");
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 64);
        request.params.insert("reasoning_effort".into(), "\"high\"".into());
        assert!(build_request(&request, &ModelLimits::not_stated(), false).is_err());
        request.params.remove("reasoning_effort");
        request.messages.push(Message { role: Role::Tool, parts: vec![Part::ToolResult { call_id: "unknown".into(), output: "{}".into(), is_error: false }] });
        assert!(build_request(&request, &ModelLimits::not_stated(), false).is_err());
        assert_eq!(classify_status(WireReply { status: 400, headers: &[], body: b"{\"error\":{\"status\":\"BUDGET_EXCEEDED\"}}" }).spent, Some(SpentKind::Credit));
    }
}
