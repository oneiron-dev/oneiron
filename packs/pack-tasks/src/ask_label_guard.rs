//! The guard on an ask's text: an ask whose text names a kind of secret (a key, a password, a token, a payment
//! credential) is refused on every surface it reaches: the question, each option's id and `then`, the `rec`'s why.
//! Pure. The refusal names the key `tasks.ask.secret_label_guard`.
// PORTED FROM crates/oneiron/src/task_verb/ask_label_guard.rs @ fc850abbb26

use crate::ask_rule::AskSpec;

/// Today's number of other words that may stand between the words of a secret's name: the default of the key
/// `tasks.ask.secret_label_qualifier_words`.
pub const DEFAULT_QUALIFIER_WORDS: i64 = 2;

/// A secret named in an ask: which kind, and in which field of the ask (`what`, `option`, `then`, `rec`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecretNamed {
    pub kind: &'static str,
    pub field: &'static str,
}

/// The kind of secret a text names, when it names one, with at most `qualifier_words` other words inside the name.
pub fn named_secret_kind(_text: &str, _qualifier_words: usize) -> Option<&'static str> {
    todo!("pure module B: the guard on an ask's text")
}

/// Checks every text of an ask.
pub fn check_spec(_spec: &AskSpec, _qualifier_words: usize) -> Result<(), SecretNamed> {
    todo!("pure module B: the guard on an ask's text")
}
