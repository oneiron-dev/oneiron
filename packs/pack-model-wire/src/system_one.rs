//! System One's packing and parsing: many typed questions in one native request, each reply parsed to its question.
//! PORT, values in and out, of `crates/oneiron-llm/src/systemone/pack.rs` (179) and of the pure parts of
//! `systemone/mod.rs` (695: `build_question`, `parse_answer`, `parse_prediction`, `valid_probabilities`,
//! `stopped_at_token_cap`), with the cases of `systemone/tests.rs` (208). Its own HTTPS client, bearer and connect
//! wait (`mod.rs` lines 427 to 448) are not carried: the request is the broker's.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// The path after the route's base path.
pub const PATH: &str = "/systemone";

/// One typed question (old `SystemOnePackQuestion`): the question as JSON text and its score levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackQuestion {
    pub question: Value,
    pub score_levels: Vec<String>,
}

/// One native request that carries many questions over one state (old `SystemOnePackRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct PackRequest {
    pub questions: Vec<PackQuestion>,
    pub state: Value,
    /// Images as (media type, standard base64), each fitted to the Setting `wire_system_one.image_edge_max`.
    pub images: Vec<(String, String)>,
}

/// One reply, parsed to its question (old `SeatAnswer` of `parse_answer`).
#[derive(Clone, Debug, PartialEq)]
pub struct PackReply {
    pub question: usize,
    pub answer: Value,
    pub probabilities: Vec<(String, f64)>,
}

/// The tag request's JSON text (CallKind::Tag) read as a pack request.
pub fn read_request(tag_request: &str) -> WireResult<PackRequest> {
    todo!("from crates/oneiron-llm/src/systemone/pack.rs")
}

/// Old `pack.rs` sealing and `build_question`: one native request. `image_edge_max` is the Setting
/// `wire_system_one.image_edge_max` (old `MAX_IMAGE_EDGE`).
pub fn build_request(request: &PackRequest, image_edge_max: u32) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-llm/src/systemone/pack.rs and mod.rs")
}

/// Old `parse_answer`, `parse_prediction`, `valid_probabilities` and `stopped_at_token_cap`: each reply to its
/// question. `response_max_bytes` is the Setting `wire_system_one.response_max_bytes` (old `MAX_RESPONSE_BYTES`).
pub fn parse_replies(reply: WireReply<'_>, request: &PackRequest, response_max_bytes: usize) -> WireResult<Vec<PackReply>> {
    todo!("from crates/oneiron-llm/src/systemone/mod.rs")
}

/// A status of System One's server as one failure.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-llm/src/systemone/mod.rs")
}
