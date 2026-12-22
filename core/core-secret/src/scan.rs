//! The write-time scan and the lift (DESIGN.md 3.16, kept from the accepted pages: "a write is
//! scanned for secrets and never refused for one, the value is lifted into custody and a handle
//! left"; ARCH-0069 `#mask-on-write`, `#handles-in-fields`).
//!
//! [`find`] is pure: it reads a text and names each span that matches one of [`PATTERNS`], a short
//! declared list lifted from today's engine (NOTES.md, "Lifted"). [`lift`] puts each found value
//! into custody (or finds it already kept, by the index of known values) and gives back the text
//! with each span replaced by its handle. The scan never refuses a write: [`lift`] fails only when
//! the keystore cannot be written. On a pack's put the Gate refuses instead (need SKILL-N4):
//! [`first_pattern_in`] names the first pattern of the content, and [`refused_for_pattern`] refuses it.

mod assignment;
mod on_put;
mod raw;
mod recovery_phrase;
mod wordlist;
#[cfg(test)]
mod phrase_layouts;
#[cfg(test)]
pub(crate) use recovery_phrase::phrase_of;

pub use on_put::{
    KEY_SCAN_ALLOWS_PATTERN, SCAN_ALLOWS_NO_PATTERN, SCAN_WINDOW_BYTES, SCAN_WINDOW_OVERLAP_BYTES,
    allowed_pattern_in_force, first_pattern_in, first_pattern_in_stored, refused_for_pattern,
    scan_allows_pattern_key, scrub_stored_in_place, scrub_text_preserving_json,
};

use crate::broker::Placement;
use crate::custody::{Handle, Kept, PutAsk, PutBy, SecretValue, put};
use crate::Keystore;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use std::ops::Range;

/// One declared pattern of the scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub name: Name,
    pub says: &'static str,
}

pub const AWS_ACCESS_KEY_ID: Name = Name::new("secret.scan.aws_access_key_id");
pub const GITHUB_TOKEN: Name = Name::new("secret.scan.github_token");
pub const GOOGLE_API_KEY: Name = Name::new("secret.scan.google_api_key");
pub const OPENAI_KEY: Name = Name::new("secret.scan.openai_key");
pub const SLACK_TOKEN: Name = Name::new("secret.scan.slack_token");
pub const STRIPE_LIVE_KEY: Name = Name::new("secret.scan.stripe_live_key");
pub const PRIVATE_KEY_BLOCK: Name = Name::new("secret.scan.private_key_block");
pub const RECOVERY_PHRASE: Name = Name::new("secret.scan.recovery_phrase");
pub const SENSITIVE_ASSIGNMENT: Name = Name::new("secret.scan.sensitive_assignment");

/// The whole list. A token is a longest run of ASCII letters, digits, `_` and `-`; a key is read at
/// a token's start or anywhere inside one (ARCH-0069 `#readers-embedded-built`).
pub const PATTERNS: &[Pattern] = &[
    Pattern { name: AWS_ACCESS_KEY_ID, says: "AKIA or ASIA, then 16 capitals or digits" },
    Pattern { name: GITHUB_TOKEN, says: "ghp_, gho_, ghu_, ghs_ or ghr_ and 36 letters or digits; github_pat_ and 70 or more token bytes" },
    Pattern { name: GOOGLE_API_KEY, says: "AIza and 35 token bytes" },
    Pattern { name: OPENAI_KEY, says: "sk-proj- and 32 or more token bytes; sk- and 48 letters or digits" },
    Pattern { name: SLACK_TOKEN, says: "xoxb-, xoxp-, xoxa-, xoxr- or xoxs- and 24 or more token bytes" },
    Pattern { name: STRIPE_LIVE_KEY, says: "sk_live_ or rk_live_ and 24 or more letters or digits" },
    Pattern { name: PRIVATE_KEY_BLOCK, says: "a PEM block whose label holds PRIVATE KEY, from its BEGIN line through its END line" },
    Pattern { name: SENSITIVE_ASSIGNMENT, says: "a value of eight or more letters and digits assigned to a credential's name (password, token, api_key, ..._secret, ...), not a stand-in, a variable or a template" },
    Pattern { name: RECOVERY_PHRASE, says: "12, 15, 18, 21 or 24 words of the BIP39 English list with a valid checksum, any case, in a run of list words whose gaps (at most 6 bytes) are all of one kind: the whole run, or its first or last words with at most 2 more; letters glued to the run's edges are read past. Not promised: a phrase cut across rows, encoded, or spelled with gaps of more than one kind. A 12-word list is refused as often as its checksum holds (1 in 16)" },
];

/// One span of a text or raw byte slice that holds a secret, by byte offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub pattern: Name,
}

impl Found {
    /// The exact byte interval (`start..end`) in the scanned input.
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

/// One span of raw bytes that holds a secret, paired with the existing custody [`Handle`] when the
/// exact matched bytes are already in custody (ARCH-0069: a secret inside an opaque or non-UTF-8
/// file that cannot be rebuilt is located, not lifted — no copy goes into custody).
///
/// Carries no secret bytes; [`start`](Self::start)..[`end`](Self::end) are exact raw byte offsets
/// into the scanned `&[u8]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundInBytes {
    pub start: usize,
    pub end: usize,
    pub pattern: Name,
    pub handle: Option<Handle>,
}

impl FoundInBytes {
    /// The exact raw byte interval (`start..end`) in the scanned byte slice.
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

struct Rule {
    pattern: Name,
    prefix: &'static str,
    /// The fewest body bytes after the prefix.
    body: usize,
    /// At a token's start the key is exactly `prefix + body`; else it runs to the token's end.
    exact: bool,
    /// Inside a token the body is letters and digits only (else token bytes).
    alphanumeric: bool,
}

const fn rule(pattern: Name, prefix: &'static str, body: usize, exact: bool, alphanumeric: bool) -> Rule {
    Rule { pattern, prefix, body, exact, alphanumeric }
}

/// Lifted from the engine's provider rules, in their order (the first that matches names it).
// PORTED FROM crates/oneiron/src/batch/secret_scan/provider_tokens.rs (`PROVIDER_RULES`, `classify_token`) and crates/oneiron-store/src/batch/secret_scan/provider_tokens.rs (`key_matches`, 84 lines): checked rule by rule, the 18 rows and the two body readings (a token's start; inside a token, fixed length, a digit or a capital) are the same.
const RULES: &[Rule] = &[
    rule(AWS_ACCESS_KEY_ID, "AKIA", 16, true, true),
    rule(AWS_ACCESS_KEY_ID, "ASIA", 16, true, true),
    rule(GITHUB_TOKEN, "ghp_", 36, true, true),
    rule(GITHUB_TOKEN, "gho_", 36, true, true),
    rule(GITHUB_TOKEN, "ghu_", 36, true, true),
    rule(GITHUB_TOKEN, "ghs_", 36, true, true),
    rule(GITHUB_TOKEN, "ghr_", 36, true, true),
    rule(GITHUB_TOKEN, "github_pat_", 70, false, false),
    rule(GOOGLE_API_KEY, "AIza", 35, true, false),
    rule(OPENAI_KEY, "sk-proj-", 32, false, false),
    rule(OPENAI_KEY, "sk-", 48, true, true),
    rule(SLACK_TOKEN, "xoxb-", 24, false, false),
    rule(SLACK_TOKEN, "xoxp-", 24, false, false),
    rule(SLACK_TOKEN, "xoxa-", 24, false, false),
    rule(SLACK_TOKEN, "xoxr-", 24, false, false),
    rule(SLACK_TOKEN, "xoxs-", 24, false, false),
    rule(STRIPE_LIVE_KEY, "sk_live_", 24, false, true),
    rule(STRIPE_LIVE_KEY, "rk_live_", 24, false, true),
];

fn token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Where `rule` reads a key at the start of `rest` (the rest of a token): the key's length.
fn key_len(rule: &Rule, rest: &[u8], at_token_start: bool) -> Option<usize> {
    let p = rule.prefix.as_bytes();
    if !rest.starts_with(p) || rest.len() < p.len() + rule.body {
        return None;
    }
    if rule.pattern == AWS_ACCESS_KEY_ID {
        let key = &rest[..p.len() + rule.body];
        return key.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()).then_some(key.len());
    }
    let allowed: fn(u8) -> bool = if !at_token_start && rule.alphanumeric { |b| b.is_ascii_alphanumeric() } else { token_byte };
    let len = if rule.exact || !at_token_start { p.len() + rule.body } else { rest.len() };
    let body = &rest[p.len()..len];
    if !body.iter().all(|&b| allowed(b)) {
        return None;
    }
    // Inside a token a real key's random body holds a digit or a capital; prose does not.
    if !at_token_start && !body.iter().any(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
        return None;
    }
    Some(len)
}

fn armored_body(body: &str) -> bool {
    let mut any = false;
    for c in body.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=') {
            any = true;
        } else if !(c.is_ascii_whitespace() || c == ':' || c == '-' || c == ',') {
            return false;
        }
    }
    any
}

/// `cut`: the text is a window the content goes on past, so a block whose END line is not in it yet and whose
/// rest is armored runs to the window's end (MED 6 of need SKILL-N4's second reading).
fn private_key_blocks(text: &str, cut: bool) -> Vec<Found> {
    const BEGIN: &str = "-----BEGIN ";
    const DASHES: &str = "-----";
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(BEGIN) {
        let start = from + at;
        let label_at = start + BEGIN.len();
        from = label_at;
        let Some(label_len) = text[label_at..].find(DASHES) else { break };
        let label = &text[label_at..label_at + label_len];
        if label.contains(['\n', '\r']) || !label.contains("PRIVATE KEY") {
            continue;
        }
        let body_at = label_at + label_len + DASHES.len();
        let end_line = format!("-----END {label}-----");
        match text[body_at..].find(&end_line) {
            Some(body_len) if armored_body(&text[body_at..body_at + body_len]) => {
                from = body_at + body_len + end_line.len();
                out.push(Found { start, end: from, pattern: PRIVATE_KEY_BLOCK });
            }
            None if cut && armored_body(&text[body_at..]) => {
                out.push(Found { start, end: text.len(), pattern: PRIVATE_KEY_BLOCK });
                break;
            }
            _ => {}
        }
    }
    out
}

/// Every span of `text` that holds a secret by [`PATTERNS`], in order, none overlapping.
pub fn find(text: &str) -> Vec<Found> {
    // A provider key inside a private key block is part of the block.
    let mut out: Vec<Found> = Vec::new();
    let mut all = spans(text, false);
    all.extend(recovery_phrase::recovery_phrases(text).into_iter().map(|(start, end)| Found { start, end, pattern: RECOVERY_PHRASE }));
    all.sort_by_key(|f| f.start);
    for f in all {
        if out.last().is_some_and(|last| f.start < last.end) {
            continue;
        }
        out.push(f);
    }
    out
}

/// Every span of raw `bytes` that holds a secret by [`PATTERNS`], in order, none overlapping.
///
/// Offsets are exact raw byte intervals into `bytes` (invalid UTF-8 bytes never shift offsets),
/// scanned across [`SCAN_WINDOW_BYTES`] windows overlapping by [`SCAN_WINDOW_OVERLAP_BYTES`] with
/// matches deduplicated cleanly across windows. Pure.
pub fn find_bytes(bytes: &[u8]) -> Vec<Found> {
    raw::find_raw_spans(bytes)
}

/// Locates every secret in raw `bytes` by exact raw byte interval (`start..end`) and pattern,
/// paired with its existing custody [`Handle`] when the exact matched bytes are already known to
/// `keystore` ([`Keystore::known_secret_of`]).
///
/// Takes `&Keystore` (never `&mut Keystore`) and returns only spans, pattern names and optional
/// existing handles: nothing is lifted, deposited, rewritten or returned as secret bytes
/// (ARCH-0069: "No copy goes into custody").
pub fn find_bytes_with_handles(keystore: &Keystore, bytes: &[u8]) -> Vec<FoundInBytes> {
    find_bytes(bytes)
        .into_iter()
        .map(|found| {
            let handle = keystore
                .known_secret_of(&bytes[found.start..found.end])
                .map(Handle);
            FoundInBytes {
                start: found.start,
                end: found.end,
                pattern: found.pattern,
                handle,
            }
        })
        .collect()
}

/// Every span of `text` that matches a pattern other than a recovery phrase (read once over the whole content, not
/// by window), sorted by start, a span inside or across another kept (the scan of a put lets one pattern through and
/// must still see another inside it). `cut`: see [`private_key_blocks`].
fn spans(text: &str, cut: bool) -> Vec<Found> {
    let mut found = private_key_blocks(text, cut);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !token_byte(bytes[i]) {
            i += 1;
            continue;
        }
        let token_start = i;
        let mut token_end = i;
        while token_end < bytes.len() && token_byte(bytes[token_end]) {
            token_end += 1;
        }
        let mut at = token_start;
        while at < token_end {
            let rest = &bytes[at..token_end];
            let hit = RULES.iter().find_map(|r| key_len(r, rest, at == token_start).map(|len| (r.pattern.clone(), len)));
            match hit {
                // A key inside a key's run is read too (a `github_pat_` token runs to its token's end).
                Some((pattern, len)) => found.push(Found { start: at, end: at + len, pattern }),
                None => {}
            }
            at += 1;
        }
        i = token_end;
    }
    // After the providers: at one start the provider's precise name wins (the sort is stable).
    found.extend(assignment::assignment_spans(text).into_iter().map(|(start, end)| Found { start, end, pattern: SENSITIVE_ASSIGNMENT }));
    found.sort_by_key(|f| f.start);
    found
}

/// What a lift asks: where the write sits, and when.
#[derive(Clone, Copy, Debug)]
pub struct LiftAsk {
    pub place: Place,
    pub now: Moment,
}

/// A write after the lift.
#[derive(Clone, Debug)]
pub struct LiftedWrite {
    /// The text with a handle in the place of each value.
    pub text: String,
    /// Values newly put into custody: the Gate writes each record and receipt in the write's commit.
    pub kept: Vec<Kept>,
    /// Handles of values custody already knew (the same value again, or an old version).
    pub known: Vec<Handle>,
}

/// Lifts every found value of `text` into custody and leaves its handle (step 3, 1.2, row 1:
/// "lifted out of a write"). Never refused for a secret.
pub fn lift(keystore: &mut Keystore, text: &str, ask: LiftAsk) -> Result<LiftedWrite, Refusal> {
    let mut out = String::with_capacity(text.len());
    let mut kept = Vec::new();
    let mut known = Vec::new();
    let mut last = 0;
    for f in find(text) {
        out.push_str(&text[last..f.start]);
        let value = &text[f.start..f.end];
        let handle = match keystore.known_secret_of(value.as_bytes()) {
            Some(secret) => {
                let h = Handle(secret);
                if !known.contains(&h) && !kept.iter().any(|k: &Kept| k.handle == h) {
                    known.push(h);
                }
                h
            }
            None => {
                let ask = PutAsk { place: ask.place, bindings: Vec::new(), placement: Placement::BearerHeader, paid: false, by: PutBy::Scan, now: ask.now };
                // A found span is never empty, so `put` can only fail on the keystore's write.
                let k = put(keystore, SecretValue::from_text(value), ask)?;
                let h = k.handle;
                kept.push(k);
                h
            }
        };
        out.push_str(&handle.text());
        last = f.end;
    }
    out.push_str(&text[last..]);
    Ok(LiftedWrite { text: out, kept, known })
}
