//! The Anthropic Messages codec. COPY of `crates/oneiron-llm/src/anthropic/wire.rs` (497), `anthropic/wire/cache.rs`
//! (170), `anthropic/stream.rs` (275), `anthropic/options.rs` (149), with the cases of `anthropic/tests.rs` (203).
//! Values in, values out: the engine's types become this crate's [`crate::forms`].
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, ModelLimits, SlotRequest, Served, StreamEvent, Usage, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// The path of a Messages request, after the route's base path (old `anthropic/backend.rs` `endpoint_path`).
pub const PATH: &str = "/messages";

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
    pub fn from_request(request: &SlotRequest) -> WireResult<MessagesOptions> {
        todo!("from crates/oneiron-llm/src/anthropic/options.rs")
    }
    /// Old `to_wire_fields`.
    pub fn to_wire_fields(&self) -> std::collections::BTreeMap<String, Value> {
        todo!("from crates/oneiron-llm/src/anthropic/options.rs")
    }
    /// Old `requires_reasoning`.
    pub fn requires_reasoning(&self) -> bool {
        todo!("from crates/oneiron-llm/src/anthropic/options.rs")
    }
}

/// Old `build_anthropic_messages_request`: checks the request against what the model takes, then shapes it.
/// `default_max_output_tokens` is the Setting `wire_messages.max_output_tokens` (old `DEFAULT_MAX_OUTPUT_TOKENS`).
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, default_max_output_tokens: u64, stream: bool) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-llm/src/anthropic/wire.rs")
}

/// Old `wire/cache.rs` `mark`: the cache marks on the request body for a tier.
pub fn mark_cache(request: &SlotRequest, body: &mut Value, tier: Option<CacheTier>) -> WireResult<()> {
    todo!("from crates/oneiron-llm/src/anthropic/wire/cache.rs")
}

/// Old `parse_anthropic_messages_response`.
pub fn parse_response(body: &Value) -> WireResult<Served> {
    todo!("from crates/oneiron-llm/src/anthropic/wire.rs")
}

/// Old `parse_anthropic_usage`.
pub fn parse_usage(usage: &Value) -> Usage {
    todo!("from crates/oneiron-llm/src/anthropic/wire.rs")
}

/// Old `classify_anthropic_status`: a status, its headers (the reset of a 429) and its body become one failure.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-llm/src/anthropic/wire.rs")
}

/// Old `stream.rs` `AnthropicMessagesStreamAccumulator`: the provider's events, one at a time, as the port's.
#[derive(Debug, Default)]
pub struct MessagesStream {
    events: Vec<StreamEvent>,
}

impl MessagesStream {
    pub fn new() -> MessagesStream {
        MessagesStream::default()
    }
    /// Old `push_event`.
    pub fn push_event(&mut self, event: Value) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/anthropic/stream.rs")
    }
    /// Old `abort_with_usage`.
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        todo!("from crates/oneiron-llm/src/anthropic/stream.rs")
    }
}
