//! The usage a filler reported, read back: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/cache_usage.rs`. Kept: cached tokens are a line of their own and
//! are never counted twice; usage that contradicts itself is not trusted (the call is counted by its quote).
//! Replaced: the provider's raw JSON (a filler reads it) and the evidence of a local worker (the local filler's).

use crate::forms::Usage;

/// Why reported usage is not trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageFault {
    /// More cached tokens than input tokens.
    CachedOverInput,
    /// The parts of the output are more than its total.
    OutputPartsOverTotal,
}

/// The usage as it may be counted, or why not (old `count`, `carry_chat_evidence`).
pub fn checked(usage: &Usage) -> Result<Usage, UsageFault> {
    let _ = usage;
    todo!("port of old models/cache_usage.rs: count, carry_chat_evidence")
}

/// The input tokens that were neither read from a cache nor written to one: what the full input price counts.
pub fn uncached_input(usage: &Usage) -> u64 {
    let _ = usage;
    todo!("port of old models/cache_usage.rs")
}
