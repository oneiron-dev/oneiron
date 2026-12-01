//! The embeddings codec. COPY of `crates/oneiron-llm/src/openai_compat/media/` (`embed_shape.rs` 246, `prepare.rs`
//! 151): the OpenAI and the Cohere shapes of an embedding request and its answer.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{SlotRequest, WireRequest, WireResult};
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

/// One request of an embedding call and how many vectors its answer holds (old `EmbedDocument`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbedDocument {
    pub count: usize,
    pub request: WireRequest,
}

impl EmbedShape {
    /// Old `prepare_embed` with `EmbedDocument::check` and `documents`: the whole call is checked before its first
    /// document is sent; texts go as one batch, a call with an image or audio part goes in its provider's own shape,
    /// one vector per part, in order (FIX 866).
    pub fn documents(self, request: &SlotRequest, wire_model: &str) -> WireResult<Vec<EmbedDocument>> {
        todo!("from crates/oneiron-llm/src/openai_compat/media/embed_shape.rs and prepare.rs")
    }
    /// Old `vectors` (with `indexed_vectors` of `openai_compat/media.rs` lines 407 to 427 for the OpenAI shape):
    /// `count` vectors in order, or none when the answer does not hold them all.
    pub fn vectors(self, reply: &Value, count: usize) -> Option<Vec<Vec<f32>>> {
        todo!("from crates/oneiron-llm/src/openai_compat/media/embed_shape.rs and media.rs")
    }
    /// Old `take_usage` and `tokens`: the input tokens one answer reports, none when it reports none.
    pub fn tokens(self, reply: &Value) -> Option<u64> {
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
