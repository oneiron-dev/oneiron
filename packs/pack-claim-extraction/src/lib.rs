//! Claim extraction: reads someone's own words and answers with candidates. This first part holds the pure
//! modules ported ahead of the pack's first build; `PORTED.md` says what each stands for.

pub mod call_labels;
pub mod declared_people;
pub mod document_segments;
pub mod hint_text;
pub mod quote_binding;
pub mod relation_candidates;
pub mod reply_wire;
pub mod screen_score;
pub mod sieve_rules;
mod sieve_words;
pub mod temporal;
pub mod turn_projection;
