//! How many tokens a request is at most, from its bytes and a model's measured ratio: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/token_ratio.rs`. Kept: a model's ratio is measured on a fixed
//! passage and a model with no measurement takes the cautious default; the estimate never undercounts a request
//! the provider would count higher. Replaced: the counting calls to a provider (a filler's) and the registry write.

use crate::forms::{Message, ToolSpec};

/// Tokens for a thousand bytes of text, for a prompt and for an answer (old `PassageCounts`, as a ratio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenRatio {
    pub prompt_milli: u64,
    pub answer_milli: u64,
}

impl TokenRatio {
    /// The ratio of a model nobody measured: one token a byte, which no tokenizer exceeds.
    pub const CAUTIOUS: TokenRatio = TokenRatio { prompt_milli: 1000, answer_milli: 1000 };
}

/// The ratio a count of the calibration passage gives (old `count_less_probe`, `o200k_counts`).
pub fn ratio_of(passage_bytes: u64, counted_tokens: u64) -> u64 {
    let _ = (passage_bytes, counted_tokens);
    todo!("port of old models/token_ratio.rs: count, count_less_probe")
}

/// The most input tokens these messages and tools are, by the ratio, rounded up.
pub fn input_tokens_at_most(messages: &[Message], tools: &[ToolSpec], ratio: &TokenRatio) -> u64 {
    let _ = (messages, tools, ratio);
    todo!("port of old models/token_ratio.rs: the estimate the old quote was made from")
}
