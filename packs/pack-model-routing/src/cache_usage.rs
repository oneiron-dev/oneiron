// PORTED FROM crates/oneiron-server/src/models/cache_usage.rs @ fc850abbb26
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
    // The old reader left a read unknown when its two counters disagreed, never either guess: here a count that
    // cannot be true leaves the whole usage untrusted, and the counters are never rewritten.
    let cached = usage.input.cache_read.checked_add(usage.input.cache_write);
    if cached.is_none_or(|cached| cached > usage.input.total) {
        return Err(UsageFault::CachedOverInput);
    }
    let parts = usage.output.text.checked_add(usage.output.reasoning);
    if parts.is_none_or(|parts| parts > usage.output.total) {
        return Err(UsageFault::OutputPartsOverTotal);
    }
    Ok(*usage)
}

/// The input tokens that were neither read from a cache nor written to one: what the full input price counts.
pub fn uncached_input(usage: &Usage) -> u64 {
    usage.input.total.saturating_sub(usage.input.cache_read).saturating_sub(usage.input.cache_write)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{InputUsage, OutputUsage};

    fn usage(total: u64, read: u64, write: u64, out: (u64, u64, u64)) -> Usage {
        Usage { input: InputUsage { total, cache_read: read, cache_write: write }, output: OutputUsage { total: out.0, text: out.1, reasoning: out.2 } }
    }

    #[test]
    fn usage_that_holds_together_is_counted_as_it_came() {
        let fine = usage(100, 60, 30, (50, 20, 30));
        assert_eq!(checked(&fine), Ok(fine));
        assert_eq!(uncached_input(&fine), 10, "cached tokens are lines of their own, counted once");
    }

    #[test]
    fn usage_that_contradicts_itself_is_not_trusted() {
        assert_eq!(checked(&usage(10, 8, 3, (0, 0, 0))), Err(UsageFault::CachedOverInput));
        assert_eq!(checked(&usage(u64::MAX, u64::MAX, 1, (0, 0, 0))), Err(UsageFault::CachedOverInput), "a sum that wraps is over");
        assert_eq!(checked(&usage(10, 0, 0, (5, 3, 3))), Err(UsageFault::OutputPartsOverTotal));
    }
}
