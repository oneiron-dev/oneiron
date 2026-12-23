//! The words of a page's text (old `linkedin_connector/page_text.rs`): every match of a conversation's text compares
//! whitespace-normalised lines ([`normalize_whitespace`]).

/// Runs of whitespace folded to one space, the ends trimmed (old `verified_send.rs`, `normalize_whitespace`).
pub fn normalize_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
