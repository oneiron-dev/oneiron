//! The chat completions codec. COPY of `crates/oneiron-llm/src/openai_compat/wire.rs` (583), `openai_compat/stream.rs`
//! (263) and `openai_compat/options.rs` (84). Values in, values out.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, ModelLimits, SlotRequest, Served, StreamEvent, Usage, WireReply, WireRequest, WireResult};
use serde_json::Value;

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
    /// Old `from_request` and `from_namespaced_value`.
    pub fn from_request(request: &SlotRequest) -> WireResult<ChatOptions> {
        todo!("from crates/oneiron-llm/src/openai_compat/options.rs")
    }
    /// Old `to_wire_fields`.
    pub fn to_wire_fields(&self) -> std::collections::BTreeMap<String, Value> {
        todo!("from crates/oneiron-llm/src/openai_compat/options.rs")
    }
    /// Old `requires_reasoning`.
    pub fn requires_reasoning(&self) -> bool {
        todo!("from crates/oneiron-llm/src/openai_compat/options.rs")
    }
}

/// Old `build_openai_chat_request`.
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, stream: bool) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `parse_openai_chat_response`. `refusal_message_max_bytes` is the Setting
/// `wire_chat.refusal_message_max_bytes` (old `MAX_REFUSAL_MESSAGE_BYTES`).
pub fn parse_response(body: &Value, refusal_message_max_bytes: usize) -> WireResult<Served> {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `openai_audio_format`.
pub fn audio_format(media_type: &str) -> Option<&'static str> {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `parse_openai_usage`.
pub fn parse_usage(usage: &Value) -> Usage {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `classify_openai_status`: the Responses and embeddings codecs and the hosted wires name it too.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `stream.rs` `OpenAiCompatStreamAccumulator`.
#[derive(Debug, Default)]
pub struct ChatStream {
    events: Vec<StreamEvent>,
}

impl ChatStream {
    pub fn new() -> ChatStream {
        ChatStream::default()
    }
    /// Old `push_chunk`.
    pub fn push_chunk(&mut self, chunk: Value) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/openai_compat/stream.rs")
    }
    /// Old `finish_eof`.
    pub fn finish_eof(&mut self) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/openai_compat/stream.rs")
    }
    /// Old `abort_with_usage`.
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        todo!("from crates/oneiron-llm/src/openai_compat/stream.rs")
    }
}
