//! The check of a request against what its model can take, before the request is built: PORT of
//! `validate_capabilities`, `require` and the three `message_has_*` of the old
//! `crates/oneiron-llm/src/openai_compat/backend.rs` (lines 161 to 270). The chat, Messages and Responses codecs call
//! it from their `build_request`, as the old `wire.rs` files did. Not carried: `admit_raw_controls` of the old
//! catalogue row (`oneiron-model/src/llm/catalog.rs`), which needs the row's capabilities (MW-3).

use crate::forms::{Failure, FailureClass, ModelLimits, Part, ResponseFormat, SlotRequest, WireResult};

/// The request's parts, in every message.
fn parts(request: &SlotRequest) -> impl Iterator<Item = &Part> {
    request.messages.iter().flat_map(|message| &message.parts)
}

fn require(held: bool, capability: &str) -> WireResult<()> {
    if held { Ok(()) } else { Err(Failure { detail: capability.to_string(), ..Failure::of(FailureClass::Unsupported) }) }
}

// NAMES[model-routing]: the old backends also refused a raw provider control (a field of `provider_options` or a
// param) that the catalogue's row of the model did not allow (`openai_compat/backend.rs` line 170,
// `anthropic/backend.rs` line 155, `gemini/wire.rs` line 14). The port's request carries the model's limits and no
// list of allowed controls: that admission is not made here yet.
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
    Ok(())
}
