// PORTED FROM crates/oneiron-store/src/write_envelope/claim_body/lexical_query_hint.rs @ fc850abbb26
//! Hints (the pack brief's row "Hints"; `crates/oneiron/src/batch/lexical_query_hints.rs` writes them through this
//! rule, lines 34 to 54 of the codec file). A hint is a question a claim would answer, written with its claim: a
//! search aid and not evidence. Each hint is trimmed; an empty one and a repeat are dropped; a hint longer than
//! [`HINT_MAX_BYTES`] refuses the whole set. The old silent stop at eight hints is not carried (the brief): every
//! hint the extractor returns is kept, up to a ceiling far above the Setting `extract.hints.ask`, past which the set
//! is refused by name, never cut.

use std::collections::BTreeSet;

/// The longest hint, in UTF-8 bytes.
pub const HINT_MAX_BYTES: usize = 256;

/// The most distinct hints one claim keeps: a ceiling on what the outside writes, not a stop.
pub const HINTS_PER_CLAIM_MAX: usize = 1024;

/// Why a claim's hints are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintRefusal {
    /// One hint is longer than [`HINT_MAX_BYTES`].
    HintTooLong,
    /// More than [`HINTS_PER_CLAIM_MAX`] distinct hints.
    TooManyHints,
}

/// The claim's hints as they are kept: trimmed, nonempty, each once, in the order given.
///
/// # Errors
///
/// [`HintRefusal`] naming the bound the set passes.
pub fn normalize_hints(hints: &[&str]) -> Result<Vec<String>, HintRefusal> {
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::new();
    for hint in hints {
        let hint = hint.trim();
        if hint.is_empty() || seen.contains(hint) {
            continue;
        }
        if hint.len() > HINT_MAX_BYTES {
            return Err(HintRefusal::HintTooLong);
        }
        if normalized.len() == HINTS_PER_CLAIM_MAX {
            return Err(HintRefusal::TooManyHints);
        }
        seen.insert(hint);
        normalized.push(hint.to_owned());
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_are_trimmed_kept_once_in_order_and_none_is_dropped_past_eight() {
        let many: Vec<String> = (0..12)
            .map(|i| format!("where does the lease start {i}"))
            .collect();
        let mut given: Vec<&str> = vec!["  when is rent due ", "", "when is rent due", "   "];
        given.extend(many.iter().map(String::as_str));
        let kept = normalize_hints(&given).expect("kept");
        assert_eq!(kept.len(), 13, "the old stop at eight is not carried");
        assert_eq!(kept[0], "when is rent due");
        assert_eq!(kept[12], "where does the lease start 11");
    }

    #[test]
    fn a_hint_too_long_or_too_many_refuses_the_set_by_name() {
        let long = "x".repeat(HINT_MAX_BYTES + 1);
        assert_eq!(
            normalize_hints(&["fine", &long]),
            Err(HintRefusal::HintTooLong)
        );
        let edge = "y".repeat(HINT_MAX_BYTES);
        assert_eq!(
            normalize_hints(&[&format!("  {edge}  ")]).map(|h| h.len()),
            Ok(1),
            "measured after the trim"
        );
        let over: Vec<String> = (0..=HINTS_PER_CLAIM_MAX).map(|i| i.to_string()).collect();
        let over: Vec<&str> = over.iter().map(String::as_str).collect();
        assert_eq!(normalize_hints(&over), Err(HintRefusal::TooManyHints));
    }
}
