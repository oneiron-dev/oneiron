//! The check of a request against what its model can take, before the request is built: PORT of
//! `validate_capabilities`, `require` and the three `message_has_*` of the old
//! `crates/oneiron-llm/src/openai_compat/backend.rs` (lines 161 to 270). The chat, Messages and Responses codecs call
//! it from their `build_request`, as the old `wire.rs` files did; with `admit_raw_controls` of the old catalogue row
//! (`oneiron-model/src/llm/catalog.rs`), read from the port's `raw_controls` and the model's limits.

use crate::forms::{Failure, FailureClass, ModelLimits, Part, ResponseFormat, SlotRequest, WireResult};
use serde_json::Value;

/// The request's parts, in every message.
pub(crate) fn parts(request: &SlotRequest) -> impl Iterator<Item = &Part> {
    request.messages.iter().flat_map(|message| &message.parts)
}

fn require(held: bool, capability: &str) -> WireResult<()> {
    if held { Ok(()) } else { Err(Failure { detail: capability.to_string(), ..Failure::of(FailureClass::Unsupported) }) }
}

/// Old `raw_control_capability` (`crates/oneiron-model/src/llm/catalog.rs`): whether a raw field is a spelling of a
/// typed control, and whether this request admits it. The ten spellings of a tool and the eight of a JSON reply
/// are admitted by name in the port's `raw_controls` (the offering pack writes them from the model's abilities);
/// the three whose VALUE decides (`response_format` that is not text, `output_config` with a format, a response
/// MIME type that is not plain text) need the JSON reply ability, as the old row did.
fn raw_control_admitted(request: &SlotRequest, limits: &ModelLimits, key: &str, value: &Value) -> bool {
    match key {
        "tools" | "tool_choice" | "functions" | "function_call" | "parallel_tool_calls" | "mcp_servers" | "toolConfig" | "tool_config" | "cachedContent" | "cached_content" | "structured_outputs"
        | "output_format" | "guided_json" | "json_schema" | "responseSchema" | "response_schema" | "responseJsonSchema" | "response_json_schema" => request.raw_controls.iter().any(|admitted| admitted == key),
        "response_format" => limits.json_response || value.get("type").and_then(Value::as_str) == Some("text"),
        "output_config" => limits.json_response || value.get("format").is_none(),
        "responseMimeType" | "response_mime_type" => limits.json_response || value.as_str() == Some("text/plain"),
        _ => true,
    }
}

/// Old `admit_raw_controls` (the same file; called at `openai_compat/backend.rs` line 170, `anthropic/backend.rs`
/// line 155, `gemini/wire.rs` line 14): every parameter and every field of every provider's options is checked
/// before a body is built. A field that does not read as JSON is left to the codec, which refuses it by its name.
fn admit_raw_controls(request: &SlotRequest, limits: &ModelLimits) -> WireResult<()> {
    let read = |text: &String| serde_json::from_str::<Value>(text).ok();
    let params = request.params.iter().filter_map(|(key, text)| Some((key.clone(), read(text)?)));
    let options = request.provider_options.values().filter_map(read).filter_map(|options| options.as_object().cloned()).flatten();
    for (key, value) in params.chain(options) {
        require(raw_control_admitted(request, limits, &key, &value), &key)?;
    }
    Ok(())
}

/// Old `validate_capabilities`: streaming when streamed, tools when it names tool specs, tool results, images and
/// audio when its parts hold them (and an audio format the chat wire names, `audio_format`), a JSON reply when it
/// asks for one, reasoning when it asks for reasoning. A capability the model lacks is `unsupported`, its name the
/// detail; an audio part of a format the wire cannot name is an `invalid_request`.
pub fn admit(request: &SlotRequest, limits: &ModelLimits, format: &ResponseFormat, requires_reasoning: bool, stream: bool, audio_format: fn(&str) -> Option<&'static str>) -> WireResult<()> {
    if stream {
        require(limits.streaming, "streaming")?;
    }
    if !request.tools.is_empty() {
        require(limits.tool_calling, "tool_calling")?;
    }
    if parts(request).any(|part| matches!(part, Part::ToolResult { .. })) {
        require(limits.tool_results, "tool_results")?;
    }
    if parts(request).any(|part| matches!(part, Part::Image { .. })) {
        require(limits.image_input, "image_input")?;
    }
    if parts(request).any(|part| matches!(part, Part::Audio { .. })) {
        require(limits.audio_input, "audio_input")?;
        if parts(request).any(|part| matches!(part, Part::Audio { media_type, .. } if audio_format(media_type).is_none())) {
            return Err(Failure { detail: "audio format".into(), ..Failure::of(FailureClass::InvalidRequest) });
        }
    }
    if matches!(format, ResponseFormat::JsonObject | ResponseFormat::JsonSchema { .. }) {
        require(limits.json_response, "json_response")?;
    }
    if requires_reasoning || request.params.contains_key("reasoning_effort") {
        require(limits.reasoning, "reasoning")?;
    }
    admit_raw_controls(request, limits)
}
