//! A secret assigned to a credential's name in a write: dotenv, shell, JSON, YAML.
// PORTED FROM crates/oneiron/src/batch/secret_scan/shapes.rs (`sensitive_assignment`, `assignment_spans`,
// `sensitive_key`, `secret_candidate`, `write_placeholder` and their helpers; FIX 7200, FIX 5392 rule 5) and
// shapes/assignment_syntax.rs (the literals, copied as they are). The write door's reading only: the release
// door's is the broker's strip. A handle this scan left reads as NEW's handle text (`[secret:...]`).

const SEGMENT_BREAKS: [char; 9] = ['\n', '\r', ',', ';', '{', '}', '&', '[', ']'];
const ASSIGNMENT_SEPARATORS: [char; 2] = ['=', ':'];
const EXPORT_PREFIX: &str = "export ";
const ASSIGNMENT_QUOTES: [char; 2] = ['"', '\''];
const HANDLE_QUOTES: [char; 3] = ['"', '\'', '`'];
const CREDENTIAL_NAMES: [&str; 14] = [
    "password", "passwd", "pwd", "secret", "token", "api_key", "apikey", "private_key", "client_secret", "access_token", "refresh_token",
    "authorization", "mnemonic", "seed_phrase",
];
const CREDENTIAL_NAME_ENDINGS: [&str; 7] = ["_password", "_passwd", "_secret", "_token", "_api_key", "_private_key", "_access_key"];
const RELEASE_PLACEHOLDERS: [&str; 5] = ["", "[redacted]", "[secret redacted]", "<redacted>", "null"];
const PLACEHOLDER_WORDS: [&str; 22] = [
    "password", "passwd", "secret", "token", "changeme", "example", "dummy", "test", "testing", "sample", "placeholder", "string", "str",
    "none", "nil", "undefined", "todo", "tbd", "foo", "bar", "baz", "redacted",
];
const PLACEHOLDER_MARKS: [&str; 8] = ["example", "changeme", "placeholder", "dummy", "redacted", "your", "change", "replace"];
const PLACEHOLDER_FILLER: [&str; 10] = ["my", "the", "a", "me", "api", "key", "access", "private", "client", "here"];
/// The shortest value the write door counts as secret material.
const MIN_SECRET_LEN: usize = 8;
/// HTTP authorization schemes that precede the credential itself.
const AUTH_SCHEMES: [&str; 4] = ["bearer", "basic", "token", "digest"];

/// A key byte as a key reading compares it: ASCII lower case, `-` and `.` read as `_`.
fn normalized_key_byte(byte: u8) -> u8 {
    match byte.to_ascii_lowercase() {
        b'-' | b'.' => b'_',
        lower => lower,
    }
}

fn normalized_eq(bytes: &[u8], expected: &[u8]) -> bool {
    bytes.len() == expected.len()
        && bytes
            .iter()
            .zip(expected)
            .all(|(&byte, &want)| normalized_key_byte(byte) == want)
}

fn sensitive_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    CREDENTIAL_NAMES
        .iter()
        .any(|name| normalized_eq(bytes, name.as_bytes()))
        || CREDENTIAL_NAME_ENDINGS.iter().any(|ending| {
            let suffix = ending.as_bytes();
            bytes.len() >= suffix.len()
                && normalized_eq(&bytes[bytes.len() - suffix.len()..], suffix)
        })
}

fn trim_value(value: &str) -> &str {
    value.trim().trim_matches(HANDLE_QUOTES).trim_end_matches([',', ';'])
}

/// Values always read as no secret, and the handle a lift leaves.
fn placeholder(value: &str) -> bool {
    let value = trim_value(value);
    RELEASE_PLACEHOLDERS
        .iter()
        .any(|p| value.eq_ignore_ascii_case(p))
        || (value.starts_with("[secret:") && value.ends_with(']'))
}

/// One character repeated as a mask: `xxxxxxxx`, `********`, `00000000`.
fn masked(value: &str) -> bool {
    let mut chars = value.chars();
    chars.next().is_some_and(|first| matches!(first, 'x' | 'X' | '*' | '.' | '#' | '0' | '-' | '_') && chars.all(|ch| ch == first))
}

/// A whole-value template, variable or elision: `<your-key>`, `{{token}}`, `${TOKEN}`, `$TOKEN`,
/// `%TOKEN%`, or an elided value that shows at most a four-character tail.
fn template(value: &str) -> bool {
    let name = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    (value.starts_with('<') && value.ends_with('>'))
        || (value.starts_with("{{") && value.ends_with("}}"))
        || (value.starts_with("${") && value.ends_with('}'))
        || value.strip_prefix('$').is_some_and(name)
        || (value.len() > 2 && value.starts_with('%') && value.ends_with('%'))
        || ["...", "\u{2026}"].iter().any(|elision| value.strip_prefix(elision).is_some_and(|tail| tail.chars().count() <= 4))
}

/// Every word a stand-in, a filler word or a number, and at least one word a mark.
fn placeholder_words(value: &str) -> bool {
    let mut count = 0usize;
    let mut has_mark = false;
    for word in value
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let is_mark = PLACEHOLDER_MARKS
            .iter()
            .any(|mark| word.eq_ignore_ascii_case(mark));
        let allowed = is_mark
            || PLACEHOLDER_WORDS
                .iter()
                .any(|w| word.eq_ignore_ascii_case(w))
            || PLACEHOLDER_FILLER
                .iter()
                .any(|f| word.eq_ignore_ascii_case(f))
            || word.bytes().all(|byte| byte.eq_ignore_ascii_case(&b'x'))
            || word.bytes().all(|byte| byte.is_ascii_digit());
        if !allowed {
            return false;
        }
        has_mark |= is_mark;
        count += 1;
    }
    count > 1 && has_mark
}

fn write_placeholder(value: &str) -> bool {
    let value = trim_value(value);
    placeholder(value)
        || PLACEHOLDER_WORDS
            .iter()
            .any(|w| value.eq_ignore_ascii_case(w))
        || masked(value)
        || template(value)
        || placeholder_words(value)
}

/// `this.apiKey`, `process.env.API_KEY`: names joined by dots. A JWT's parts are long and carry digits.
fn dotted_name(value: &str) -> bool {
    value.contains('.')
        && value.split('.').all(|part| {
            part.as_bytes().first().is_some_and(|first| first.is_ascii_alphabetic() || matches!(first, b'_' | b'$'))
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
                && (part.len() <= 3 || !part.bytes().any(|byte| byte.is_ascii_digit()))
        })
}

/// The value's first word (after an HTTP auth scheme), when it reads as a real secret: letters and
/// digits, at least eight characters, and not a call, an index, a template, a variable, a path or
/// a dotted name.
fn secret_candidate(value: &str) -> Option<&str> {
    let mut words = value.split_whitespace().map(trim_value);
    let mut candidate = words.next()?;
    if AUTH_SCHEMES
        .iter()
        .any(|scheme| candidate.eq_ignore_ascii_case(scheme))
    {
        candidate = words.next()?;
    }
    if candidate.len() < MIN_SECRET_LEN
        || write_placeholder(candidate)
        || candidate.contains(['(', ')', '[', ']', '{', '}', '<', '>'])
        || candidate.starts_with(['$', '%', '@', '&', '*', '#', '/', '~'])
        || candidate.starts_with("./")
        || candidate.starts_with("../")
        || dotted_name(candidate)
    {
        return None;
    }
    (candidate.bytes().any(|byte| byte.is_ascii_alphabetic()) && candidate.bytes().any(|byte| byte.is_ascii_digit())).then_some(candidate)
}

fn assigned_key(key: &str) -> &str {
    key.trim().trim_start_matches(EXPORT_PREFIX).trim().trim_matches(ASSIGNMENT_QUOTES)
}

fn assigned_value(value: &str) -> &str {
    value.trim().trim_matches(ASSIGNMENT_QUOTES)
}

/// The span of a secret assigned to a credential's name within one already-split segment, by byte
/// offsets relative to `segment`.
pub(super) fn assignment_span_in_segment(segment: &str) -> Option<(usize, usize)> {
    let (key, value) = segment.split_once(ASSIGNMENT_SEPARATORS)?;
    if !sensitive_key(assigned_key(key)) {
        return None;
    }
    let candidate = secret_candidate(assigned_value(value))?;
    let start = candidate.as_ptr() as usize - segment.as_ptr() as usize;
    Some((start, start + candidate.len()))
}

/// True when `bytes[start..end]` is the body of a secret handle (`[secret:<12 lowercase hex>]`)
/// enclosed by `[` and `]` in `bytes`. Because `[` and `]` break assignment segments, skipping
/// handle text avoids misclassifying `[secret:<id>]` as a `secret:` sensitive assignment.
pub(super) fn is_secret_handle_segment(bytes: &[u8], start: usize, end: usize) -> bool {
    start > 0
        && bytes[start - 1] == b'['
        && bytes.get(end) == Some(&b']')
        && bytes[start..end]
            .strip_prefix(b"secret:")
            .is_some_and(|rest| {
                rest.len() == 12
                    && rest
                        .iter()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            })
}

/// Every span of `text` where a value is assigned to a credential's name, by byte offsets.
pub(super) fn assignment_spans(text: &str) -> Vec<(usize, usize)> {
    let base = text.as_ptr() as usize;
    text.split(SEGMENT_BREAKS)
        .filter_map(|line| {
            let offset = line.as_ptr() as usize - base;
            if is_secret_handle_segment(text.as_bytes(), offset, offset + line.len()) {
                return None;
            }
            let (rel_start, rel_end) = assignment_span_in_segment(line)?;
            Some((offset + rel_start, offset + rel_end))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        assignment_spans(text).into_iter().map(|(s, e)| &text[s..e]).collect()
    }

    /// SC1, SC3: a value assigned to a credential's name is found in dotenv, shell, JSON and YAML;
    /// a stand-in, a variable, a template, a dotted name or prose is not.
    #[test]
    fn a_value_assigned_to_a_credentials_name_is_found_and_a_stand_in_is_not() {
        // Every value is made up here, from a letter, a digit and a count, so the source holds no
        // credential-shaped literal: none is or was a credential of anyone.
        let made = |letters: &str, digits: &str| letters.repeat(2) + &digits.repeat(3) + letters;
        let (password, token, client_secret, bearer) = (made("Zq", "81"), made("abc", "4"), made("sV", "9"), made("abcd", "12"));
        let text = format!("DB_PASSWORD={password}\n");
        assert_eq!(found(&text), [password.as_str()]);
        let text = format!("export GITHUB_TOKEN='{token}'");
        assert_eq!(found(&text), [token.as_str()]);
        let text = format!(r#"{{"client_secret": "{client_secret}"}}"#);
        assert_eq!(found(&text), [client_secret.as_str()]);
        let text = format!("authorization: Bearer {bearer}");
        assert_eq!(found(&text), [bearer.as_str()]);
        for stand_in in [
            format!("password=example-key-{}", made("", "01234")),
            "API_KEY=$API_KEY".into(),
            "token: <your-token>".into(),
            "secret=xxxxxxxx".into(),
            "api_key: your_api_key_here".into(),
            "token = this.config.token".into(),
            format!("password: [secret:{}]", made("ab", "12")),
            "the token is fine".into(),
            format!("name={token}"),
        ] {
            assert!(found(&stand_in).is_empty(), "{stand_in}");
        }
    }
}
