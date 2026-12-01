// COPIED FROM crates/oneiron-browser/src/secret_fields.rs @ fc850abbb26
//! One classifier for the secrets a page or a window shows (FIX 8028,
//! OF-560; ARCH-0069 secret custody): card numbers, card security codes,
//! one-time codes and passwords. A field it names becomes a run-bound
//! secret handle where it is found (the custody of a run); its row shows
//! the handle, and a card its last four digits too, never the secret, and a
//! screenshot masks the same fields.
//!
//! The rule (`secret_field_policy`, CALLS row): an autocomplete token
//! decides first; then the accessibility tree's `protected` property or an
//! input of type password; then the label phrases a text field's label or
//! description names; then a text field showing only mask glyphs; last, a
//! value that is a card number alone (12 to 19 digits, spaces and hyphens
//! between, passing Luhn). A digit count alone never makes a security code
//! or a one-time code.
//!
//! Changes against the old file: the forms derive no JSON schema (the pack's forms are its declaration's); every
//! function is public, as the spine and the driver call them; `prose_codes` keeps the codes it found in a set beside
//! the list (the old `contains` on the list was quadratic in the count of codes); the facts of a field, a text read
//! for codes or echoes, the count of echoes and the work of one echo read (text bytes times secret bytes) have a
//! ceiling in code, refused by name; the echo scan tests the token's edge before it compares a secret (the same
//! answer, fewer comparisons).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ops::RangeInclusive;

/// The longest text the readers of this module take, in bytes (a page's prose, a field's value, a label). A text past
/// it is refused, never read in part: a mask that reads half a text could show the other half.
pub const SECRET_TEXT_BYTES_CEILING: usize = 4 * 1024 * 1024;

/// The most `(secret, shown)` pairs one echo read takes.
pub const SECRET_ECHOES_CEILING: usize = 4096;

/// The most byte comparisons one echo read may need: the text's length times the bytes of all its secrets (the scan
/// tries every secret at every place that starts a token). A page chooses both, through its text and its secret fields.
pub const SECRET_ECHO_WORK_CEILING: u64 = 1 << 32;

/// A text or a list past a ceiling of this module: nothing of it is read or shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretReadTooLarge {
    TextBytes { bytes: usize, ceiling: usize },
    Echoes { count: usize, ceiling: usize },
    EchoWork { work: u64, ceiling: u64 },
}

fn bounded(text: &str) -> Result<&str, SecretReadTooLarge> {
    if text.len() > SECRET_TEXT_BYTES_CEILING {
        return Err(SecretReadTooLarge::TextBytes { bytes: text.len(), ceiling: SECRET_TEXT_BYTES_CEILING });
    }
    Ok(text)
}

/// What kind of secret a field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
    /// A payment card number: its row shows its last four digits and its
    /// handle.
    Card,
    /// A card's security code (CVV, CVC): its row shows its handle only.
    Cvv,
    /// A one-time code: its row shows its handle only.
    Otp,
    /// A password, passcode or PIN: its row shows its handle only.
    Password,
}

/// The secret a row's value is: its kind, and the run-bound handle it
/// became where it was found, or why it has none. The row's `value` shows
/// the handle (a card its last four digits too), never the secret; a type
/// or expect names the handle as its `secret`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowSecret {
    pub kind: SecretKind,
    /// The handle (`scN`) the value became, held for this run alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// Why the field shows `[secret]` with no handle: the value was not
    /// taken into custody. A field with no value carries neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<SecretNote>,
}

/// Why a secret field's value became no handle. Its row shows `[secret]`,
/// never the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretNote {
    /// The page shows the field concealed (mask glyphs): there is no value
    /// to take.
    Concealed,
    /// This browser's host keeps no secret custody.
    NoCustody,
    /// The host's custody refused to take the value.
    Refused,
}

/// What a row shows in place of a secret that became no handle, and what
/// a locator or scope key holds in place of any secret, so it stays the
/// same however the secret's handle changes.
pub const SECRET_MARK: &str = "[secret]";

/// The digits a card number alone holds (`secret_field_policy`).
const CARD_DIGITS: RangeInclusive<usize> = 12..=19;

/// The roles of rows that hold typed text, any of which may be secret.
pub const TEXT_ROLES: &[&str] = &["textbox", "searchbox", "combobox", "spinbutton"];

/// What a toolkit shows in place of a concealed field's text.
const MASK_GLYPHS: &[char] = &['•', '●', '∙', '*'];

/// Autocomplete tokens that name a secret field, in the order they decide.
const AUTOCOMPLETE: &[(&str, SecretKind)] = &[
    ("cc-number", SecretKind::Card),
    ("cc-csc", SecretKind::Cvv),
    ("one-time-code", SecretKind::Otp),
    ("current-password", SecretKind::Password),
    ("new-password", SecretKind::Password),
];

/// Words in a text field's label or description that mark it secret, in
/// the order they decide: a "card security code" is a security code.
const SECRET_PHRASES: &[(&[&str], SecretKind)] = &[
    (&["cvv"], SecretKind::Cvv),
    (&["cvc"], SecretKind::Cvv),
    (&["security", "code"], SecretKind::Cvv),
    (&["card", "verification"], SecretKind::Cvv),
    (&["one", "time"], SecretKind::Otp),
    (&["otp"], SecretKind::Otp),
    (&["verification", "code"], SecretKind::Otp),
    (&["card", "number"], SecretKind::Card),
    (&["password"], SecretKind::Password),
    (&["passcode"], SecretKind::Password),
    (&["passphrase"], SecretKind::Password),
    (&["pin"], SecretKind::Password),
];

/// The words that label a one-time code in a page's prose (FIX 8337,
/// `otp_prose_policy`, CALLS row, open): "your code is 123456", "OTP:
/// 4821", "verification code 77-31-09". Only the token a label names is the
/// code, never a number alone.
const PROSE_CODE_LABELS: &[&[&str]] = &[
    &["one", "time", "code"],
    &["one", "time", "password"],
    &["one", "time", "passcode"],
    &["one", "time", "pin"],
    &["verification", "code"],
    &["security", "code"],
    &["confirmation", "code"],
    &["login", "code"],
    &["sign", "in", "code"],
    &["access", "code"],
    &["authentication", "code"],
    &["otp"],
    &["passcode"],
    &["your", "code"],
];
/// Words that may stand between a code's label and the code.
const PROSE_CODE_FILLERS: &[&str] = &["is", "was", "reads"];

/// What one field shows the classifier: its row's role, the accessibility
/// tree's `protected` property, its input type and autocomplete tokens
/// (a page's DOM, none on a desktop), its label and description, and its
/// value as the page holds it (a text row's text).
pub struct FieldFacts<'a> {
    pub role: &'a str,
    pub protected: bool,
    pub input_type: Option<&'a str>,
    pub autocomplete: Option<&'a str>,
    pub label: &'a str,
    pub description: &'a str,
    pub value: &'a str,
}

/// The kind of secret a field holds, if it holds one
/// (`secret_field_policy`, CALLS row). A fact past [`SECRET_TEXT_BYTES_CEILING`] is refused.
pub fn classify(facts: &FieldFacts<'_>) -> Result<Option<SecretKind>, SecretReadTooLarge> {
    for text in [facts.role, facts.label, facts.description, facts.value] {
        bounded(text)?;
    }
    for text in [facts.input_type, facts.autocomplete].into_iter().flatten() {
        bounded(text)?;
    }
    Ok(secret_field_policy(facts))
}

fn secret_field_policy(facts: &FieldFacts<'_>) -> Option<SecretKind> {
    if let Some(tokens) = facts.autocomplete {
        let named = AUTOCOMPLETE.iter().find(|(token, _)| {
            tokens
                .split_ascii_whitespace()
                .any(|named| named.eq_ignore_ascii_case(token))
        });
        if let Some((_, kind)) = named {
            return Some(*kind);
        }
    }
    if facts.protected
        || facts
            .input_type
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("password"))
    {
        return Some(SecretKind::Password);
    }
    if TEXT_ROLES.contains(&facts.role) {
        let phrase = SECRET_PHRASES.iter().find(|(phrase, _)| {
            has_phrase(facts.label, phrase) || has_phrase(facts.description, phrase)
        });
        if let Some((_, kind)) = phrase {
            return Some(*kind);
        }
        if masked(facts.label) || masked(facts.value) {
            return Some(SecretKind::Password);
        }
    }
    card_alone(facts.value).then_some(SecretKind::Card)
}

/// The one-time codes `text` names in prose (FIX 8337): each token, of
/// letters, digits and hyphens with a digit in it, that follows a label of
/// [`PROSE_CODE_LABELS`] as the next word but for [`PROSE_CODE_FILLERS`].
/// Each code once, in the order it first stands; a text past [`SECRET_TEXT_BYTES_CEILING`] is refused.
pub fn prose_codes(text: &str) -> Result<Vec<&str>, SecretReadTooLarge> {
    let words = word_spans(bounded(text)?);
    let mut codes = Vec::new();
    let mut seen = BTreeSet::new();
    for at in 0..words.len() {
        for label in PROSE_CODE_LABELS {
            let named = words.get(at..at + label.len()).is_some_and(|run| {
                run.iter()
                    .zip(label.iter())
                    .all(|((word, _), want)| word == want)
            });
            if !named {
                continue;
            }
            let mut next = at + label.len();
            while words
                .get(next)
                .is_some_and(|(word, _)| PROSE_CODE_FILLERS.contains(&word.as_str()))
            {
                next += 1;
            }
            let Some((_, start)) = words.get(next) else {
                continue;
            };
            let rest = &text[*start..];
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '-'))
                .unwrap_or(rest.len());
            let code = rest[..end].trim_end_matches('-');
            if code.chars().any(|c| c.is_ascii_digit()) && seen.insert(code) {
                codes.push(code);
            }
        }
    }
    Ok(codes)
}

/// Each word of `text` (a run of letters and digits), lowercased, with
/// where it starts.
fn word_spans(text: &str) -> Vec<(String, usize)> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                words.push((text[from..at].to_lowercase(), from));
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// Whether `text` is nothing but mask glyphs, as a concealed field shows it.
pub fn masked(text: &str) -> bool {
    let mut glyphs = text.chars().filter(|c| !c.is_whitespace()).peekable();
    glyphs.peek().is_some() && glyphs.all(|c| MASK_GLYPHS.contains(&c))
}

/// Whether `name` holds the words of `phrase` in a row, ignoring case.
pub fn has_phrase(name: &str, phrase: &[&str]) -> bool {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    words
        .windows(phrase.len())
        .any(|w| w.iter().zip(phrase).all(|(a, b)| a == b))
}

/// Whether `value` is a card number alone: 12 to 19 digits, single spaces
/// or hyphens between them, not all zero, passing Luhn.
fn card_alone(value: &str) -> bool {
    let text = value.trim();
    let edges = text.starts_with(|c: char| c.is_ascii_digit())
        && text.ends_with(|c: char| c.is_ascii_digit());
    if !edges
        || !text
            .chars()
            .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
        || text.contains("  ")
        || text.contains("--")
    {
        return false;
    }
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if !CARD_DIGITS.contains(&digits.len()) || digits.iter().all(|d| *d == 0) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(at, digit)| match (at % 2, digit * 2) {
            (0, _) => *digit,
            (_, doubled) if doubled > 9 => doubled - 9,
            (_, doubled) => doubled,
        })
        .sum();
    sum.is_multiple_of(10)
}

/// What a secret field's row shows in its value's place
/// (`secret_display_policy`, CALLS row): a card's last four digits and its
/// handle, or its handle only when it holds fewer than four digits; any
/// other secret its handle only; `[secret]` when it became no handle.
pub fn secret_display_policy(kind: SecretKind, value: &str, handle: Option<&str>) -> String {
    let Some(handle) = handle else {
        return SECRET_MARK.to_owned();
    };
    let digits: Vec<char> = value.chars().filter(char::is_ascii_digit).collect();
    match kind {
        SecretKind::Card if digits.len() >= 4 => {
            let last: String = digits[digits.len() - 4..].iter().collect();
            format!("…{last} [secret {handle}]")
        }
        _ => format!("[secret {handle}]"),
    }
}

/// `text` with every secret of one read that it shows in place replaced
/// (`secret_echo_policy`, CALLS row): each `(secret, shown)` pair's secret,
/// found as a whole token (no letter or digit just before or after it), the
/// longest first where two start at one place, gives way to `shown`. None
/// when the text shows none of them. A text past [`SECRET_TEXT_BYTES_CEILING`] or more than
/// [`SECRET_ECHOES_CEILING`] pairs are refused.
pub fn secret_echo_policy(text: &str, echoes: &[(&str, &str)]) -> Result<Option<String>, SecretReadTooLarge> {
    bounded(text)?;
    if echoes.len() > SECRET_ECHOES_CEILING {
        return Err(SecretReadTooLarge::Echoes { count: echoes.len(), ceiling: SECRET_ECHOES_CEILING });
    }
    let secret_bytes: u64 = echoes.iter().map(|(secret, _)| secret.len() as u64).sum();
    let work = secret_bytes.saturating_mul(text.len() as u64);
    if work > SECRET_ECHO_WORK_CEILING {
        return Err(SecretReadTooLarge::EchoWork { work, ceiling: SECRET_ECHO_WORK_CEILING });
    }
    if echoes.is_empty() || text.is_empty() {
        return Ok(None);
    }
    let mut out = String::with_capacity(text.len());
    let mut hit = false;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let before = text[..at].chars().next_back();
        let found = echoes
            .iter()
            .filter(|_| token_edge(before))
            .filter(|(secret, _)| !secret.is_empty() && rest.starts_with(secret))
            .filter(|(secret, _)| token_edge(text[at + secret.len()..].chars().next()))
            .max_by_key(|(secret, _)| secret.len());
        match found {
            Some((secret, shown)) => {
                out.push_str(shown);
                at += secret.len();
                hit = true;
            }
            None => {
                let next = rest.chars().next().map_or(1, char::len_utf8);
                out.push_str(&rest[..next]);
                at += next;
            }
        }
    }
    Ok(hit.then_some(out))
}

/// Whether `neighbour` ends a token: the text's edge, or no letter or digit.
fn token_edge(neighbour: Option<char>) -> bool {
    neighbour.is_none_or(|c| !c.is_alphanumeric())
}

/// Whether a held secret of `kind` is what a field shows
/// (`secret_compare_policy`, CALLS row): the same bytes, or for a card
/// the same digits, as a card field groups what was typed into it.
pub fn secret_compare_policy(kind: Option<SecretKind>, held: &str, shown: &str) -> bool {
    if held == shown {
        return true;
    }
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    kind == Some(SecretKind::Card) && !digits(held).is_empty() && digits(held) == digits(shown)
}

/// The page's own twin of [`classify`] (CUA E9; FIX 8028, owner-asked
/// defensive hardening): a recorder's script runs it before any field's
/// text leaves its page, so a secret is withheld where it is typed. Its
/// rules are this module's own tables, read into the script here, with the
/// same order and matching (`secret_field_policy`): an exact autocomplete
/// token; an input of type password; a text role's label or description
/// naming a phrase as whole words; a text role's label or text that is mask
/// glyphs only; last, a value that is a card number alone. A page shows no
/// `protected` property: its input type stands for it. `text` reads a name
/// or description with each card number in it, and any of mask glyphs
/// only, as [`SECRET_MARK`].
pub fn page_predicate() -> String {
    let autocomplete: Vec<serde_json::Value> = AUTOCOMPLETE
        .iter()
        .map(|(token, kind)| serde_json::json!([token, kind]))
        .collect();
    let phrases: Vec<serde_json::Value> = SECRET_PHRASES
        .iter()
        .map(|(words, kind)| serde_json::json!([words, kind]))
        .collect();
    let glyphs: Vec<String> = MASK_GLYPHS.iter().map(char::to_string).collect();
    let rules = serde_json::json!({
        "auto": autocomplete,
        "roles": TEXT_ROLES,
        "phrases": phrases,
        "glyphs": glyphs,
        "card": [CARD_DIGITS.start(), CARD_DIGITS.end()],
        "mark": SECRET_MARK,
        "password": SecretKind::Password,
        "cardKind": SecretKind::Card,
        "prose": PROSE_CODE_LABELS,
        "fillers": PROSE_CODE_FILLERS,
    });
    PAGE_PREDICATE.replace("__RULES__", &rules.to_string())
}

/// The page twin's code; `__RULES__` is the tables `page_predicate` reads.
const PAGE_PREDICATE: &str = r##"((R) => {
  const words = (t) => (t || "").split(/[^\p{L}\p{N}]+/u).filter(Boolean).map((w) => w.toLowerCase());
  const hasPhrase = (t, phrase) => {
    const w = words(t);
    for (let at = 0; at + phrase.length <= w.length; at += 1) {
      if (phrase.every((word, i) => w[at + i] === word)) return true;
    }
    return false;
  };
  const masked = (t) => {
    const glyphs = Array.from(t || "").filter((c) => !/\s/.test(c));
    return glyphs.length > 0 && glyphs.every((c) => R.glyphs.includes(c));
  };
  const cardAlone = (v) => {
    const t = (v || "").trim();
    if (!/^[0-9]/.test(t) || !/[0-9]$/.test(t) || /[^0-9 -]/.test(t)) return false;
    if (t.includes("  ") || t.includes("--")) return false;
    const d = t.replace(/[^0-9]/g, "");
    if (d.length < R.card[0] || d.length > R.card[1] || /^0+$/.test(d)) return false;
    let sum = 0;
    for (let at = 0; at < d.length; at += 1) {
      let x = Number(d[d.length - 1 - at]);
      if (at % 2 === 1) { x *= 2; if (x > 9) x -= 9; }
      sum += x;
    }
    return sum % 10 === 0;
  };
  const kind = (f) => {
    const tokens = (f.autocomplete || "").split(/[\t\n\f\r ]+/).filter(Boolean)
      .map((t) => t.toLowerCase());
    const named = R.auto.find(([token]) => tokens.includes(token));
    if (named) return named[1];
    if ((f.type || "").trim().toLowerCase() === "password") return R.password;
    if (R.roles.includes(f.role)) {
      const phrase = R.phrases.find(([p]) => hasPhrase(f.label, p) || hasPhrase(f.description, p));
      if (phrase) return phrase[1];
      if (masked(f.label) || masked(f.value)) return R.password;
    }
    return cardAlone(f.value) ? R.cardKind : null;
  };
  const prose = (t) => {
    const found = [];
    const re = /[\p{L}\p{N}]+/gu;
    let m;
    while ((m = re.exec(t)) !== null) found.push([m[0].toLowerCase(), m.index]);
    const spans = new Map();
    for (let at = 0; at < found.length; at += 1) {
      for (const label of R.prose) {
        if (!label.every((word, i) => found[at + i] && found[at + i][0] === word)) continue;
        let next = at + label.length;
        while (found[next] && R.fillers.includes(found[next][0])) next += 1;
        if (!found[next]) continue;
        const code = /^[\p{L}\p{N}-]+/u.exec(t.slice(found[next][1]))[0].replace(/-+$/, "");
        if (/[0-9]/.test(code)) spans.set(found[next][1], code.length);
      }
    }
    let out = t;
    for (const [at, n] of [...spans].sort((a, b) => b[0] - a[0])) out = out.slice(0, at) + R.mark + out.slice(at + n);
    return out;
  };
  const text = (t) => {
    if (masked(t) || cardAlone(t)) return R.mark;
    const cards = (t || "").replace(/[0-9][0-9 -]*[0-9]/g, (run) => (cardAlone(run) ? R.mark : run));
    return prose(cards);
  };
  return {kind: kind, text: text};
})(__RULES__)"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(role: &'a str, label: &'a str, value: &'a str) -> FieldFacts<'a> {
        FieldFacts { role, protected: false, input_type: None, autocomplete: None, label, description: "", value }
    }

    fn kind(f: &FieldFacts<'_>) -> Option<SecretKind> {
        classify(f).expect("within the ceiling")
    }

    #[test]
    fn fix_8028_the_order_autocomplete_then_protected_then_label_then_mask_then_card() {
        let mut f = facts("textbox", "Password", "");
        f.autocomplete = Some("billing CC-CSC");
        assert_eq!(kind(&f), Some(SecretKind::Cvv), "an autocomplete token decides first");
        let mut f = facts("textbox", "Card number", "");
        f.protected = true;
        assert_eq!(kind(&f), Some(SecretKind::Password), "protected outranks a label phrase");
        let mut f = facts("button", "", "");
        f.input_type = Some(" Password ");
        assert_eq!(kind(&f), Some(SecretKind::Password));
        assert_eq!(kind(&facts("textbox", "Card security code", "")), Some(SecretKind::Cvv));
        assert_eq!(kind(&facts("textbox", "One-time code", "")), Some(SecretKind::Otp));
        assert_eq!(kind(&facts("textbox", "Name", "•••• ••")), Some(SecretKind::Password));
        assert_eq!(kind(&facts("button", "Password", "")), None, "a label phrase counts on a text role only");
        assert_eq!(kind(&facts("cell", "", "4111 1111 1111 1111")), Some(SecretKind::Card));
    }

    #[test]
    fn a_digit_count_alone_makes_no_code_and_a_card_needs_luhn() {
        assert_eq!(kind(&facts("textbox", "Amount", "123456")), None);
        assert_eq!(kind(&facts("cell", "", "4111 1111 1111 1112")), None, "fails Luhn");
        assert_eq!(kind(&facts("cell", "", "0000 0000 0000")), None, "all zero");
        assert_eq!(kind(&facts("cell", "", "4111  1111 1111 1111")), None, "a double space");
        assert_eq!(kind(&facts("cell", "", "4111-1111-1111-1111")), Some(SecretKind::Card));
        assert_eq!(kind(&facts("cell", "", "-4111111111111111")), None, "a hyphen at an edge");
    }

    #[test]
    fn fix_8337_a_code_in_prose_is_the_token_a_label_names() {
        fn codes(t: &str) -> Vec<&str> {
            prose_codes(t).expect("within the ceiling")
        }
        assert_eq!(codes("Your code is 123456."), vec!["123456"]);
        assert_eq!(codes("OTP: 4821 and otp 4821"), vec!["4821"]);
        assert_eq!(codes("verification code 77-31-09-"), vec!["77-31-09"]);
        assert_eq!(codes("Call 555 1234 today"), Vec::<&str>::new());
        assert_eq!(codes("your code is ready"), Vec::<&str>::new(), "a token with no digit is no code");
    }

    #[test]
    fn a_secret_row_shows_its_handle_and_a_card_its_last_four() {
        assert_eq!(secret_display_policy(SecretKind::Card, "4111 1111 1111 1234", Some("sc1")), "…1234 [secret sc1]");
        assert_eq!(secret_display_policy(SecretKind::Card, "12", Some("sc1")), "[secret sc1]");
        assert_eq!(secret_display_policy(SecretKind::Otp, "123456", Some("sc2")), "[secret sc2]");
        assert_eq!(secret_display_policy(SecretKind::Password, "hunter2", None), SECRET_MARK);
    }

    #[test]
    fn an_echo_is_replaced_as_a_whole_token_longest_first() {
        let echo = |t: &str, e: &[(&str, &str)]| secret_echo_policy(t, e).expect("within the ceiling");
        let pairs = [("1234", "[secret sc1]"), ("123456", "[secret sc2]")];
        assert_eq!(echo("code 123456 ok", &pairs).as_deref(), Some("code [secret sc2] ok"));
        assert_eq!(echo("a1234b", &pairs), None, "no whole token");
        assert_eq!(echo("1234", &pairs).as_deref(), Some("[secret sc1]"));
        assert_eq!(echo("nothing", &pairs), None);
        assert_eq!(echo("é1234é", &pairs), None, "a letter outside ASCII is no edge");
    }

    #[test]
    fn a_held_card_matches_the_grouped_digits_a_field_shows() {
        assert!(secret_compare_policy(Some(SecretKind::Card), "4111111111111111", "4111 1111 1111 1111"));
        assert!(!secret_compare_policy(Some(SecretKind::Password), "4111111111111111", "4111 1111 1111 1111"));
        assert!(!secret_compare_policy(Some(SecretKind::Card), "", "x"));
        assert!(secret_compare_policy(None, "same", "same"));
    }

    #[test]
    fn a_text_or_a_list_past_its_ceiling_is_refused_by_name() {
        let long = "1".repeat(SECRET_TEXT_BYTES_CEILING + 1);
        let too_long = SecretReadTooLarge::TextBytes { bytes: long.len(), ceiling: SECRET_TEXT_BYTES_CEILING };
        assert_eq!(prose_codes(&long), Err(too_long));
        assert_eq!(secret_echo_policy(&long, &[("1", "x")]), Err(too_long));
        assert_eq!(classify(&facts("textbox", "", &long)), Err(too_long));
        let secret = "7".repeat(4096);
        let page = "1 ".repeat(1 << 20);
        assert_eq!(
            secret_echo_policy(&page, &[(secret.as_str(), "x")]),
            Err(SecretReadTooLarge::EchoWork { work: 4096 * (2 << 20), ceiling: SECRET_ECHO_WORK_CEILING })
        );
        let many = vec![("1", "x"); SECRET_ECHOES_CEILING + 1];
        assert_eq!(
            secret_echo_policy("1", &many),
            Err(SecretReadTooLarge::Echoes { count: many.len(), ceiling: SECRET_ECHOES_CEILING })
        );
    }

    #[test]
    fn the_page_twin_carries_this_modules_tables() {
        let script = page_predicate();
        assert!(!script.contains("__RULES__"));
        assert!(script.contains("one-time-code") && script.contains("passphrase") && script.contains(SECRET_MARK));
    }
}
