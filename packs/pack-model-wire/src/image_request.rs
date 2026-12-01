//! The image and video request builders. COPY of `crates/oneiron-gen/src/gemini/prepare.rs` (210),
//! `gemini/clip_length.rs` (56), `openai_compat/prepare.rs` (88) with the cases of `openai_compat/tests.rs` (72),
//! and `openrouter/wire.rs` (151).
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, ImageContent, Part, SlotRequest, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// Old `VIDEO_REFERENCE_SLOTS` (both builders).
pub const VIDEO_REFERENCE_SLOTS: usize = 1;

/// A Gemini image call, checked (old `gemini/prepare.rs` `PreparedImage`): its instruction and its
/// `generationConfig`. Its reference images are encoded only as it is sent, never here.
#[derive(Clone, Debug, PartialEq)]
pub struct GeminiPreparedImage {
    pub prompt: String,
    pub config: Value,
}

/// A Gemini video job, checked (old `PreparedVideo`): its prompt and its `parameters`.
#[derive(Clone, Debug, PartialEq)]
pub struct GeminiPreparedVideo {
    pub prompt: String,
    pub parameters: Value,
}

/// An OpenAI image call, checked (old `openai_compat/prepare.rs` `PreparedImage`): the model it answers as and
/// its fields, the provider's model name among them.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenAiPreparedImage {
    pub model: String,
    pub fields: std::collections::BTreeMap<String, Value>,
}

/// An OpenAI video job, checked (old `PreparedVideo`): its fields.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenAiPreparedVideo {
    pub fields: std::collections::BTreeMap<String, Value>,
}

/// Old `gemini/prepare.rs` `prepare_image`.
pub fn gemini_prepare_image(request: &SlotRequest) -> WireResult<GeminiPreparedImage> {
    todo!("from crates/oneiron-gen/src/gemini/prepare.rs")
}

/// Old `gemini/prepare.rs` `prepare_video`.
pub fn gemini_prepare_video(request: &SlotRequest) -> WireResult<GeminiPreparedVideo> {
    todo!("from crates/oneiron-gen/src/gemini/prepare.rs")
}

/// Old `gemini/prepare.rs` `inline_image`.
pub fn gemini_inline_image(media_type: &str, image: &ImageContent) -> Option<Value> {
    todo!("from crates/oneiron-gen/src/gemini/prepare.rs")
}

/// Old `gemini/clip_length.rs` `mp4_duration_ms`: bounded by the clip's own length.
pub fn mp4_duration_ms(clip: &[u8]) -> Option<u64> {
    todo!("from crates/oneiron-gen/src/gemini/clip_length.rs")
}

/// Old `openai_compat/prepare.rs` `prepare_image`.
pub fn openai_prepare_image(request: &SlotRequest, wire_model: &str) -> WireResult<OpenAiPreparedImage> {
    todo!("from crates/oneiron-gen/src/openai_compat/prepare.rs")
}

/// Old `openai_compat/prepare.rs` `prepare_video`.
pub fn openai_prepare_video(request: &SlotRequest, wire_model: &str) -> WireResult<OpenAiPreparedVideo> {
    todo!("from crates/oneiron-gen/src/openai_compat/prepare.rs")
}

/// Old `openrouter/wire.rs` `build_image_request`.
pub fn openrouter_build_image_request(request: &SlotRequest) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-gen/src/openrouter/wire.rs")
}

/// Old `openrouter/wire.rs` `parse_image_response`.
pub fn openrouter_parse_image_response(body: &Value, wire_model: &str) -> WireResult<Vec<Part>> {
    todo!("from crates/oneiron-gen/src/openrouter/wire.rs")
}

/// Old `openrouter/wire.rs` `classify_image_status`.
pub fn openrouter_classify_image_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-gen/src/openrouter/wire.rs")
}
