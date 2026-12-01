//! The embeddings codec. COPY of `crates/oneiron-llm/src/openai_compat/media/` (`embed_shape.rs` 246, `prepare.rs`
//! 151): the OpenAI and the Cohere shapes of an embedding request and its answer.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Part, SlotRequest, Usage, WireRequest, WireResult};
use serde_json::Value;

/// Old `OPENAI_EMBEDDINGS_PATH` and `COHERE_EMBED_PATH`, after the route's base path.
pub const OPENAI_PATH: &str = "/embeddings";
pub const COHERE_PATH: &str = "/embed";

/// Old `embed_shape.rs` `EmbedShape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbedShape {
    OpenAi,
    Cohere,
}

impl EmbedShape {
    /// Old `prepare_embed` with `EmbedDocument::check` and `documents`: one request for every text part, in order.
    pub fn build_request(self, request: &SlotRequest) -> WireResult<WireRequest> {
        todo!("from crates/oneiron-llm/src/openai_compat/media/embed_shape.rs and prepare.rs")
    }
    /// Old `vectors`: `count` vectors in order, as `Part::Vector`s, or none when the answer does not hold them all.
    pub fn vectors(self, reply: &Value, count: usize) -> WireResult<Vec<Part>> {
        todo!("from crates/oneiron-llm/src/openai_compat/media/embed_shape.rs")
    }
    /// Old `take_usage` and `tokens`.
    pub fn usage(self, reply: &Value) -> Option<Usage> {
        todo!("from crates/oneiron-llm/src/openai_compat/media/embed_shape.rs")
    }
}

/// Old `prepare.rs` `only_text`.
pub fn only_text(request: &SlotRequest) -> bool {
    todo!("from crates/oneiron-llm/src/openai_compat/media/prepare.rs")
}

/// Old `prepare.rs` `form_fields`.
pub fn form_fields(fields: &std::collections::BTreeMap<String, Value>) -> std::collections::BTreeMap<String, String> {
    todo!("from crates/oneiron-llm/src/openai_compat/media/prepare.rs")
}

/// Old `prepare.rs` `audio_extension`.
pub fn audio_extension(media_type: &str) -> &'static str {
    todo!("from crates/oneiron-llm/src/openai_compat/media/prepare.rs")
}
