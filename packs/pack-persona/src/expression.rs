//! Which value of how a person wants to be spoken to stands, and the bounds of a value: pure.
//!
//! PORT of `crates/oneiron/src/claim/expression_preference.rs` (the order of precedence, lines 56 to 85; a value
//! that holds from a later moment is refused, lines 113 to 121) and `crates/oneiron/src/claim/predicate_validators.rs`
//! (the language tag and the style token, lines 16 to 60). When Memory offers one value by subject and predicate
//! (G137) the ranking leaves the body.

use crate::forms::{ExpressionValue, Formality, Register, SaidBy, predicates};
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;

/// The most bytes of a language tag (BCP 47's longest, old `MAX_EXPRESSION_LANGUAGE_TAG_BYTES`).
pub const LANGUAGE_TAG_MAX_BYTES: usize = 35;
/// The most bytes of a style token (old `MAX_EXPRESSION_STYLE_TOKEN_BYTES`).
pub const STYLE_TOKEN_MAX_BYTES: usize = 64;

/// A language tag as the old validator took it: 2 to 35 ASCII bytes; subtags split by `-`, each 1 to 8 letters
/// or digits; the first 2 to 8 lower-case letters; a region of two letters is upper case; a script of four is
/// title case; any other subtag is lower case or digits.
pub fn valid_language(value: &str) -> bool {
    if !(2..=LANGUAGE_TAG_MAX_BYTES).contains(&value.len()) || !value.is_ascii() {
        return false;
    }
    let parts: Vec<&str> = value.split('-').collect();
    if parts.iter().any(|p| p.is_empty() || p.len() > 8 || !p.bytes().all(|b| b.is_ascii_alphanumeric())) {
        return false;
    }
    if parts[0].len() < 2 || !parts[0].bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    parts.iter().skip(1).all(|part| {
        let bytes = part.as_bytes();
        if part.len() == 2 && bytes.iter().all(u8::is_ascii_alphabetic) {
            bytes.iter().all(u8::is_ascii_uppercase)
        } else if part.len() == 4 && bytes[0].is_ascii_uppercase() && bytes[1..].iter().all(u8::is_ascii_lowercase) {
            true
        } else {
            bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
    })
}

/// A style token: 1 to 64 bytes, a lower-case letter first, then lower-case letters, digits, `_` and `-`.
pub fn valid_style(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= STYLE_TOKEN_MAX_BYTES
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

const REGISTERS: [(Register, &str); 3] = [(Register::Casual, "casual"), (Register::Neutral, "neutral"), (Register::Formal, "formal")];
const FORMALITIES: [(Formality, &str); 5] = [
    (Formality::None, "none"),
    (Formality::Teineigo, "teineigo"),
    (Formality::Sonkeigo, "sonkeigo"),
    (Formality::Kenjogo, "kenjogo"),
    (Formality::Adaptive, "adaptive"),
];

/// The claim a value is written as: its predicate and its words. A value past its bound is refused.
pub fn to_claim(value: &ExpressionValue) -> Result<(Name, String), Refusal> {
    let refused = |what: &str| Refusal::new(words::VALUE_REFUSED, format!("{what} is not one this family takes"));
    match value {
        ExpressionValue::Language(tag) if valid_language(tag) => Ok((predicates::LANGUAGE, tag.clone())),
        ExpressionValue::Language(_) => Err(refused("the language tag")),
        ExpressionValue::Style(token) if valid_style(token) => Ok((predicates::STYLE, token.clone())),
        ExpressionValue::Style(_) => Err(refused("the style token")),
        ExpressionValue::Register(r) => Ok((predicates::REGISTER, word_of(&REGISTERS, r).to_string())),
        ExpressionValue::Formality(f) => Ok((predicates::FORMALITY, word_of(&FORMALITIES, f).to_string())),
    }
}

/// The value a claim of this family holds; `None` for a predicate or words this family does not write.
pub fn from_claim(predicate: &Name, value: &str) -> Option<ExpressionValue> {
    if predicate == &predicates::LANGUAGE {
        valid_language(value).then(|| ExpressionValue::Language(value.to_string()))
    } else if predicate == &predicates::STYLE {
        valid_style(value).then(|| ExpressionValue::Style(value.to_string()))
    } else if predicate == &predicates::REGISTER {
        REGISTERS.iter().find(|(_, w)| *w == value).map(|(r, _)| ExpressionValue::Register(*r))
    } else if predicate == &predicates::FORMALITY {
        FORMALITIES.iter().find(|(_, w)| *w == value).map(|(f, _)| ExpressionValue::Formality(*f))
    } else {
        None
    }
}

fn word_of<T: PartialEq>(table: &[(T, &'static str)], value: &T) -> &'static str {
    table.iter().find(|(v, _)| v == value).map(|(_, w)| *w).expect("every value of the enum has its word")
}

/// Who said a value, from the claim's source; a source this family does not write is no value of it.
pub fn said_by(source: Source) -> Option<SaidBy> {
    match source {
        Source::UserStated => Some(SaidBy::Stated),
        Source::Observed => Some(SaidBy::Observed),
        Source::Inferred => Some(SaidBy::Inferred),
        _ => None,
    }
}

/// The source a value is written with: the person about themselves states; anyone else observes; a proposal infers.
pub fn source_of(said: SaidBy) -> Source {
    match said {
        SaidBy::Stated => Source::UserStated,
        SaidBy::Observed => Source::Observed,
        SaidBy::Inferred => Source::Inferred,
    }
}

/// A value that would hold from a moment after now is refused: this family schedules nothing (old lines 113 to 121:
/// a later `valid_from` would win and hide the standing value until its moment).
pub fn holds_from(from: Option<Moment>, now: Moment) -> Result<Moment, Refusal> {
    match from {
        Some(from) if from > now => Err(Refusal::new(words::FROM_LATER, "a preference holds from now or from before, never from later")),
        Some(from) => Ok(from),
        None => Ok(now),
    }
}

/// One live claim of the family, as the ranking needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub predicate: Name,
    pub said_by: SaidBy,
    /// When it holds from (old `valid_from`).
    pub from: Moment,
    /// When the vault learned it (old `learned_at`).
    pub learned: Moment,
    pub claim: RowKey,
}

/// The order of precedence, highest wins: stated over observed over inferred, then the later `from`, then the
/// later learned, then the larger key (old `expression_preference_order`: rank, valid_from, learned_at, id).
pub fn order(c: &Candidate) -> (u8, Moment, Moment, &RowKey) {
    let rank = match c.said_by {
        SaidBy::Stated => 3,
        SaidBy::Observed => 2,
        SaidBy::Inferred => 1,
    };
    (rank, c.from, c.learned, &c.claim)
}

/// The winner for each predicate, in the order language, register, formality, style.
pub fn live_values(candidates: &[Candidate]) -> Vec<&Candidate> {
    [predicates::LANGUAGE, predicates::REGISTER, predicates::FORMALITY, predicates::STYLE]
        .iter()
        .filter_map(|p| candidates.iter().filter(|c| &c.predicate == p).max_by(|a, b| order(a).cmp(&order(b))))
        .collect()
}
