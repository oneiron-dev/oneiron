//! The Gemini codec. COPY of `crates/oneiron-llm/src/gemini/wire.rs` (241) and `gemini/stream.rs` (282), with the
//! cases of `gemini/tests.rs` (218).
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, ModelLimits, SlotRequest, Served, StreamEvent, Usage, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// Old `build_request`: `/models/<model>:generateContent` (or `:streamGenerateContent`) after the base path.
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, stream: bool) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-llm/src/gemini/wire.rs")
}

/// Old `parse_response`.
pub fn parse_response(body: Value) -> WireResult<Served> {
    todo!("from crates/oneiron-llm/src/gemini/wire.rs")
}

/// Old `classify_status`.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-llm/src/gemini/wire.rs")
}

/// Old `stream.rs` `GeminiAccumulator`.
#[derive(Debug, Default)]
pub struct GeminiStream {
    events: Vec<StreamEvent>,
}

impl GeminiStream {
    pub fn new() -> GeminiStream {
        GeminiStream::default()
    }
    /// Old `push`.
    pub fn push(&mut self, chunk: Value) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/gemini/stream.rs")
    }
    /// Old `abort`.
    pub fn abort(&mut self, usage: Usage) -> Vec<StreamEvent> {
        todo!("from crates/oneiron-llm/src/gemini/stream.rs")
    }
}
