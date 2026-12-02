//! The guard on an ask's text: an ask whose text names a kind of secret (a key, a password, a token, a payment
//! credential) is refused on every surface it reaches: the question, each option's id and `then`, the `rec`'s why.
//! Pure. The refusal names the key `tasks.ask.secret_label_guard`.
// PORTED FROM crates/oneiron/src/task_verb/ask_label_guard.rs @ fc850abbb26

use crate::ask_rule::AskSpec;

/// Today's number of other words that may stand between the words of a secret's name: the default of the key
/// `tasks.ask.secret_label_qualifier_words`.
pub const DEFAULT_QUALIFIER_WORDS: i64 = 2;

/// A secret named in an ask: which kind, and in which text of the ask (the question, an option, an option's then,
/// the recommendation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecretNamed {
    pub kind: &'static str,
    pub field: &'static str,
}

/// A kind of secret an ask may not ask for, and the phrases that name it. A phrase matches its words in order,
/// each compared without case; a kind written as one word or as two is listed both ways.
struct SecretKind {
    name: &'static str,
    phrases: &'static [&'static [&'static str]],
}

const SECRET_KINDS: &[SecretKind] = &[
    SecretKind { name: "password", phrases: &[&["password"]] },
    SecretKind { name: "passcode", phrases: &[&["passcode"], &["pass", "code"]] },
    SecretKind { name: "passphrase", phrases: &[&["passphrase"], &["pass", "phrase"]] },
    SecretKind { name: "PIN", phrases: &[&["pin"]] },
    SecretKind { name: "one-time code", phrases: &[&["one", "time", "code"], &["otp"], &["verification", "code"], &["2fa", "code"], &["mfa", "code"]] },
    SecretKind { name: "card security code", phrases: &[&["cvv"], &["cvc"], &["card", "security", "code"]] },
    SecretKind { name: "card number", phrases: &[&["card", "number"]] },
    SecretKind { name: "seed or recovery phrase", phrases: &[&["seed", "phrase"], &["recovery", "phrase"]] },
    SecretKind { name: "private key", phrases: &[&["private", "key"]] },
    SecretKind { name: "API key", phrases: &[&["api", "key"], &["apikey"]] },
    SecretKind { name: "access token", phrases: &[&["access", "token"]] },
    SecretKind { name: "secret key", phrases: &[&["secret", "key"]] },
];

/// Words that end a phrase's run when they stand between two of its words: a qualifier is a name or an adjective,
/// never one of these ("Run verification on the code?" names no one-time code).
const FUNCTION_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "can", "do", "does", "for", "from", "has", "have", "he", "her", "his", "i", "if", "in", "into", "is", "it", "its", "me", "my", "no", "not", "of", "on", "or", "our", "she", "so",
    "than", "that", "the", "their", "them", "then", "they", "this", "to", "us", "was", "we", "were", "what", "when", "which", "who", "will", "with", "you", "your",
];

/// The kind of secret a text names, when it names one, with at most `qualifier_words` other words between two
/// words of a name. Words are split at every character that is no letter and no digit (`one-time code`, `api_key`
/// and `API key` are words apart; `pinned` and `opinion` never match `pin`); the lone `s` a possessive leaves is
/// dropped; the last word of a name also matches its plural in `s`.
pub fn named_secret_kind(text: &str, qualifier_words: usize) -> Option<&'static str> {
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty() && !word.eq_ignore_ascii_case("s")).collect();
    SECRET_KINDS.iter().find(|kind| kind.phrases.iter().any(|phrase| (0..words.len()).any(|start| phrase_starts(phrase, &words[start..], qualifier_words)))).map(|kind| kind.name)
}

/// `phrase` starts at the first of `words` and goes on in order, each later word of it after at most
/// `qualifier_words` words that are no function words.
fn phrase_starts(phrase: &[&str], words: &[&str], qualifier_words: usize) -> bool {
    let (Some((want, rest)), Some((word, after))) = (phrase.split_first(), words.split_first()) else { return false };
    if !word_names(want, word, rest.is_empty()) {
        return false;
    }
    rest.is_empty() || (0..=qualifier_words.min(after.len())).any(|skip| after[..skip].iter().all(|word| !is_function_word(word)) && phrase_starts(rest, &after[skip..], qualifier_words))
}

/// `word` is the list word `want`, without case; the last word of a phrase may also stand as its plural in `s`.
fn word_names(want: &str, word: &str, last: bool) -> bool {
    want.eq_ignore_ascii_case(word) || (last && word.strip_suffix(['s', 'S']).is_some_and(|stem| want.eq_ignore_ascii_case(stem)))
}

fn is_function_word(word: &str) -> bool {
    FUNCTION_WORDS.iter().any(|function| function.eq_ignore_ascii_case(word))
}

/// Checks every text of an ask that reaches the one asked: the question, each option's id and `then`, and the
/// recommendation's why.
pub fn check_spec(spec: &AskSpec, qualifier_words: usize) -> Result<(), SecretNamed> {
    let texts = [("question", spec.what.as_str())].into_iter().chain(spec.options.iter().flat_map(|option| [("option", option.id.as_str()), ("option's then", option.then.as_str())])).chain(spec.rec.iter().map(|rec| ("recommendation", rec.why.as_str())));
    for (field, text) in texts {
        if let Some(kind) = named_secret_kind(text, qualifier_words) {
            return Err(SecretNamed { kind, field });
        }
    }
    Ok(())
}
