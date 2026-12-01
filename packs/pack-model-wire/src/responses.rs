//! The Responses codec and the chain's plan. COPY of `crates/oneiron-llm/src/openai_compat/responses.rs` (349) and
//! `openai_compat/responses/` (`chain.rs` 85, `output.rs` 136, `stream.rs` 282, `turn.rs` 201). The digest of an
//! item is the core's fingerprint, not the standard hasher (one place instead of many: a1).
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{ChainRow, ModelLimits, SlotRequest, Served, StreamEvent, Usage, WireRequest, WireResult};
use core_pack_api::base::fingerprint::Id;
use serde_json::Value;

/// The path after the route's base path.
pub const PATH: &str = "/responses";
/// The provider's code for an earlier answer it no longer knows (old `RESPONSES_PREVIOUS_NOT_FOUND`).
pub const PREVIOUS_NOT_FOUND: &str = "previous_response_not_found";
/// The provider's code for too many sockets (old `RESPONSES_SOCKET_LIMIT`).
pub const SOCKET_LIMIT: &str = "websocket_connection_limit_reached";

/// One turn: the request and the input items it carries (old `OpenAiResponsesTurn`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResponsesTurn {
    pub request: WireRequest,
    /// Every input item of the whole conversation, in order.
    pub items: Vec<Value>,
    /// True when the turn names an earlier answer (`previous_response_id`) and carries only the new items.
    pub chained: bool,
    /// The provider keeps the answer (`store`).
    pub stored: bool,
}

/// Where a chain stands in memory while one call is served (old `OpenAiResponsesChain`): the earlier answer's id
/// and the digests of the items it covered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResponsesChain {
    response_id: Option<String>,
    digests: Vec<Id>,
}

impl ResponsesChain {
    /// Old `plan`: the earlier answer's id and the items still to send, or none and every item.
    pub fn plan<'t>(&self, items: &'t [Value]) -> (Option<&str>, &'t [Value]) {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
    }
    /// Old `extended_by`.
    pub fn extended_by(&self, items: &[Value]) -> bool {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
    }
    /// Old `record`.
    pub fn record(&mut self, items: &[Value], response: &Value) {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
    }
    /// Old `clear`.
    pub fn clear(&mut self) {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
    }
    /// Old `response_id`.
    pub fn response_id(&self) -> Option<&str> {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
    }
    /// Old `resumed`: a chain from the stored row's id over these items.
    pub fn resumed(items: &[Value], row: &ChainRow) -> ResponsesChain {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
    }
}

/// Old `responses_item_digests`, through the fingerprint.
pub fn item_digests(items: &[Value]) -> Vec<Id> {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/chain.rs")
}

/// Old `responses_can_carry`.
pub fn can_carry(request: &SlotRequest) -> bool {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/turn.rs")
}

/// Old `build_openai_responses_turn`. `store` is the Setting `wire_responses.store_at_provider`.
pub fn build_turn(request: &SlotRequest, limits: &ModelLimits, chain: &ResponsesChain, store: bool, stream: bool) -> WireResult<ResponsesTurn> {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/turn.rs")
}

/// Old `openai_responses_items`: one message as input items.
pub fn items_of(message: &crate::forms::Message) -> Vec<Value> {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/turn.rs")
}

/// Old `output.rs` `responses_event_type`.
pub fn event_type(event: &Value) -> &str {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/output.rs")
}

/// Old `responses_event_is_terminal`.
pub fn event_is_terminal(event: &Value) -> bool {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/output.rs")
}

/// Old `responses_error_code`.
pub fn error_code(event: &Value) -> Option<&str> {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/output.rs")
}

/// Old `parse_openai_responses_output`.
pub fn parse_output(response: &Value) -> WireResult<Served> {
    todo!("from crates/oneiron-llm/src/openai_compat/responses/output.rs")
}

/// Old `responses/stream.rs` `OpenAiResponsesStreamAccumulator`.
#[derive(Debug, Default)]
pub struct ResponsesStream {
    events: Vec<StreamEvent>,
}

impl ResponsesStream {
    pub fn new() -> ResponsesStream {
        ResponsesStream::default()
    }
    pub fn push_event(&mut self, event: &Value) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/stream.rs")
    }
    pub fn finish_eof(&mut self) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/stream.rs")
    }
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        todo!("from crates/oneiron-llm/src/openai_compat/responses/stream.rs")
    }
}
