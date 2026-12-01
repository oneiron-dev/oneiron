//! The image and video request builders. COPY of `crates/oneiron-gen/src/gemini/prepare.rs` (210),
//! `gemini/clip_length.rs` (56), `openai_compat/prepare.rs` (88) with the cases of `openai_compat/tests.rs` (72),
//! and `openrouter/wire.rs` (151).
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, ImageContent, Part, SlotRequest, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// Old `VIDEO_REFERENCE_SLOTS` (both builders).
pub const VIDEO_REFERENCE_SLOTS: usize = 1;

/// An image request prepared from the request's parts (old `PreparedImage`): the prompt, the reference images,
/// the mask.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedImage {
    pub prompt: String,
    pub references: Vec<(String, ImageContent)>,
    pub mask: Option<(String, ImageContent)>,
}

/// A video request prepared (old `PreparedVideo`).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedVideo {
    pub prompt: String,
    pub reference: Option<(String, ImageContent)>,
    pub seconds: Option<u64>,
}

/// Old `gemini/prepare.rs` `prepare_image`.
pub fn gemini_prepare_image(request: &SlotRequest) -> WireResult<PreparedImage> {
    todo!("from crates/oneiron-gen/src/gemini/prepare.rs")
}

/// Old `gemini/prepare.rs` `prepare_video`.
pub fn gemini_prepare_video(request: &SlotRequest) -> WireResult<PreparedVideo> {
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
pub fn openai_prepare_image(request: &SlotRequest, wire_model: &str) -> WireResult<PreparedImage> {
    todo!("from crates/oneiron-gen/src/openai_compat/prepare.rs")
}

/// Old `openai_compat/prepare.rs` `prepare_video`.
pub fn openai_prepare_video(request: &SlotRequest, wire_model: &str) -> WireResult<PreparedVideo> {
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
