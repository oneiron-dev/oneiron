//! The scan of a pack's put (need SKILL-N4): the old engine scanned content at its write door
//! (`batch/secret_scan` in the old repository); here the Gate hands the content of a pack's put (a row's text
//! fields, a staged blob) to [`first_pattern_in`] and refuses the put with [`refused_for_pattern`] when it names a
//! pattern, so nothing is stored. The Owner may let ONE named pattern through with the risky Setting
//! [`KEY_SCAN_ALLOWS_PATTERN`], whose default [`SCAN_ALLOWS_NO_PATTERN`] lets none through.
//!
//! What this can NOT reach: no keystore, no row, no custody; it reads the bytes it is handed and answers a name of
//! [`PATTERNS`], never a byte of the content.

use super::recovery_phrase::phrase_spans;
use super::{PATTERNS, RECOVERY_PHRASE, spans};
use crate::settings::refused_by_setting;
use crate::words::CONTENT_HOLDS_A_SECRET;
use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, KeyDecl, Value};

/// The most bytes one read of the patterns holds: the ceiling of this parser (some of its readers search ahead, so
/// their work grows faster than the bytes). Longer content is read in windows of this size.
pub const SCAN_WINDOW_BYTES: usize = 64 * 1024;
/// The bytes a window shares with the one before it: a value of the patterns no longer than this lies whole inside
/// one window, so a window's edge hides none of it.
pub const SCAN_WINDOW_OVERLAP_BYTES: usize = 16 * 1024;

/// The one pattern of [`PATTERNS`] whose values a pack's put may hold: a `Name` of a pattern.
pub const KEY_SCAN_ALLOWS_PATTERN: Name = Name::new("secret.scan_allows_pattern");
/// The default of [`KEY_SCAN_ALLOWS_PATTERN`]: a name no pattern has, so none is let through.
pub const SCAN_ALLOWS_NO_PATTERN: Name = Name::new("secret.scan.no_pattern");

/// The declaration of [`KEY_SCAN_ALLOWS_PATTERN`]: risky (letting a secret be stored as plain content is a loss that
/// cannot be undone once the bytes have travelled), at the vault, [`SCAN_ALLOWS_NO_PATTERN`] by default and when a
/// row cannot be read. Names have no order, so every change of the key is judged loose.
pub fn scan_allows_pattern_key() -> KeyDecl {
    let none = Value::Name(SCAN_ALLOWS_NO_PATTERN);
    KeyDecl::new(KEY_SCAN_ALLOWS_PATTERN, none.clone(), none, CompareRule::NotComparable).risky()
}

/// The pattern the Owner allows, from the value of [`KEY_SCAN_ALLOWS_PATTERN`] the Gate read: a `Name` of one of
/// [`PATTERNS`]. Anything else (no value, another type, a name no pattern has) allows none.
pub fn allowed_pattern_in_force(value: Option<&Value>) -> Option<Name> {
    match value {
        Some(Value::Name(name)) if PATTERNS.iter().any(|p| p.name == *name) => Some(name.clone()),
        _ => None,
    }
}

/// The first pattern of [`PATTERNS`] found in `content`, by where its value starts, other than `allowed`: its name
/// only, never the bytes it matched. A value of `allowed` hides no value of another pattern inside or across it. Pure. One read holds at most [`SCAN_WINDOW_BYTES`]; longer content is read
/// whole, window after window, each sharing [`SCAN_WINDOW_OVERLAP_BYTES`] with the one before; a private key block
/// whose END line lies past a window's end is named in that window. Bytes that are not
/// UTF-8 end a token as a space does, so a blob of any kind is read. A recovery phrase is read once over the whole
/// content, its bytes as they are, by the one reader (`recovery_phrase::phrase_spans`: its contract is there).
pub fn first_pattern_in(content: &[u8], allowed: Option<&Name>) -> Option<Name> {
    let phrase_at = if allowed == Some(&RECOVERY_PHRASE) { None } else { phrase_spans(content.iter().copied()).first().map(|span| span.0) };
    let mut start = 0;
    loop {
        let end = content.len().min(start + SCAN_WINDOW_BYTES);
        let text = String::from_utf8_lossy(&content[start..end]);
        if let Some(found) = spans(&text, end < content.len()).into_iter().find(|f| Some(&f.pattern) != allowed) {
            return Some(if phrase_at.is_some_and(|at| at < start + found.start) { RECOVERY_PHRASE } else { found.pattern });
        }
        if end == content.len() {
            return phrase_at.map(|_| RECOVERY_PHRASE);
        }
        start += SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
    }
}

/// The first pattern of [`PATTERNS`], other than `allowed`, in a row's body as the Store keeps it: the body read
/// whole by [`first_pattern_in`] (the one phrase reader needs no framing: a length byte is a gap or a stray letter),
/// then, for a body in the stored form (`core_rows::form`), each decoded string, run of bytes and list of small
/// numbers by itself. Pure; it names a pattern, never a byte.
pub fn first_pattern_in_stored(stored: &[u8], allowed: Option<&Name>) -> Option<Name> {
    first_pattern_in(stored, allowed).or_else(|| decoded_runs(stored).iter().find_map(|run| first_pattern_in(run, allowed)))
}

/// The strings, runs of bytes and lists of small numbers of a body in the stored form (`core_rows::form`), each
/// whole, in the order they are written; none for bytes that are not the stored form.
pub(super) fn decoded_runs(stored: &[u8]) -> Vec<Vec<u8>> {
    let record = stored.split_first().filter(|(version, _)| **version == core_rows::form::FORM_V1).and_then(|(_, mut rest)| {
        let value = rmpv::decode::read_value(&mut rest).ok()?;
        rest.is_empty().then_some(value)
    });
    let mut runs = Vec::new();
    record.iter().for_each(|record| text_runs(record, &mut runs));
    runs
}

/// The strings and runs of bytes of a decoded record, each whole, in the order they are written.
fn text_runs(value: &rmpv::Value, runs: &mut Vec<Vec<u8>>) {
    use rmpv::Value;
    match value {
        Value::String(text) => runs.push(text.as_bytes().to_vec()),
        Value::Binary(bytes) | Value::Ext(_, bytes) => runs.push(bytes.clone()),
        Value::Array(items) => match items.iter().map(|item| item.as_u64().and_then(|n| u8::try_from(n).ok())).collect::<Option<Vec<u8>>>() {
            Some(bytes) if !bytes.is_empty() => runs.push(bytes),
            _ => items.iter().for_each(|item| text_runs(item, runs)),
        },
        Value::Map(entries) => entries.iter().for_each(|(key, item)| {
            text_runs(key, runs);
            text_runs(item, runs);
        }),
        _ => {}
    }
}

/// The refusal of a put whose content holds a value of `pattern`: Secret's word, the pattern's name, `put` (which
/// put held it: the caller names a row by its table and its place in the batch, a blob by its hash, never a byte of
/// the content) and the Setting that would let that one pattern through. It names no byte of the content.
pub fn refused_for_pattern(pattern: &Name, put: &str) -> Refusal {
    let why = format!("{put} holds a value of the pattern {pattern}, so nothing of the act's put is stored");
    refused_by_setting(CONTENT_HOLDS_A_SECRET, KEY_SCAN_ALLOWS_PATTERN, &why)
}

/// Maps `slice` into a `String` of the exact same byte length, replacing every invalid UTF-8 byte
/// with NUL (`\0`) so every valid UTF-8 byte stays at its original byte offset.
fn same_len_utf8(slice: &[u8]) -> String {
    let mut out = String::with_capacity(slice.len());
    for chunk in slice.utf8_chunks() {
        out.push_str(chunk.valid());
        for _ in chunk.invalid() {
            out.push('\0');
        }
    }
    debug_assert_eq!(out.len(), slice.len());
    out
}

/// Every span in `content` matching a pattern other than `allowed`, as `(start, end, is_phrase)` in
/// exact byte offsets of `content`.
fn matched_spans_in_bytes(content: &[u8], allowed: Option<&Name>) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    if allowed != Some(&RECOVERY_PHRASE) {
        out.extend(
            phrase_spans(content.iter().copied())
                .into_iter()
                .map(|(s, e)| (s, e, true)),
        );
    }
    let mut start = 0;
    loop {
        let end = content.len().min(start + SCAN_WINDOW_BYTES);
        let mapped = same_len_utf8(&content[start..end]);
        for found in spans(&mapped, end < content.len()) {
            if Some(&found.pattern) != allowed {
                out.push((start + found.start, start + found.end, false));
            }
        }
        if end == content.len() {
            break;
        }
        start += SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
    }
    out
}

/// Scrubs every span of `bytes` matching a pattern of [`PATTERNS`] other than `allowed` into
/// `[redacted]` (or `*` per ASCII letter for recovery phrases), preserving JSON quotes, escapes,
/// and structural punctuation so JSON/text responses remain valid and decodable while holding no
/// raw matched bytes. Pure.
pub fn scrub_text_preserving_json(bytes: &[u8], allowed: Option<&Name>) -> Vec<u8> {
    if first_pattern_in(bytes, allowed).is_none() {
        return bytes.to_vec();
    }
    let mut cur = bytes.to_vec();
    for _ in 0..8 {
        if first_pattern_in(&cur, allowed).is_none() {
            break;
        }
        let found = matched_spans_in_bytes(&cur, allowed);
        if found.is_empty() {
            break;
        }
        let mut mask = vec![0u8; cur.len()];
        for (s, e, is_phrase) in found {
            let e = e.min(cur.len());
            if is_phrase {
                for i in s..e {
                    if cur[i].is_ascii_alphabetic() {
                        mask[i] = 2;
                    }
                }
            } else {
                let mut i = s;
                while i < e {
                    if cur[i] == b'\\' && i + 1 < e && cur[i + 1].is_ascii() {
                        i += 2;
                        continue;
                    }
                    if matches!(
                        cur[i],
                        b'"' | b'{' | b'}' | b'[' | b']' | b',' | b':' | b'\n' | b'\r'
                    ) {
                        i += 1;
                        continue;
                    }
                    mask[i] = 1;
                    i += 1;
                }
            }
        }
        let mut next = Vec::with_capacity(cur.len());
        let mut i = 0;
        while i < cur.len() {
            match mask[i] {
                0 => {
                    next.push(cur[i]);
                    i += 1;
                }
                2 => {
                    next.push(b'*');
                    i += 1;
                }
                _ => {
                    while i < cur.len() && mask[i] == 1 {
                        i += 1;
                    }
                    next.extend_from_slice(crate::broker::STRIPPED);
                }
            }
        }
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

/// Scrubs matched secret patterns inside `bytes` in place, preserving exact byte length and
/// leaving non-printable framing bytes (`< 0x20`) and invalid UTF-8 bytes untouched so binary
/// encodings such as `postcard` stay valid. Returns `true` when `first_pattern_in_stored` is now
/// `None`.
pub fn scrub_stored_in_place(bytes: &mut [u8], allowed: Option<&Name>) -> bool {
    if first_pattern_in_stored(bytes, allowed).is_none() {
        return true;
    }
    for _ in 0..8 {
        if first_pattern_in_stored(bytes, allowed).is_none() {
            return true;
        }
        let found = matched_spans_in_bytes(bytes, allowed);
        if found.is_empty() {
            break;
        }
        let mut valid_utf8 = vec![false; bytes.len()];
        let mut at = 0;
        for chunk in bytes.utf8_chunks() {
            let vlen = chunk.valid().len();
            valid_utf8[at..at + vlen].fill(true);
            at += vlen + chunk.invalid().len();
        }
        let mut changed = false;
        for (s, e, is_phrase) in found {
            let e = e.min(bytes.len());
            for i in s..e {
                let scrub = if is_phrase {
                    bytes[i].is_ascii_alphabetic()
                } else {
                    valid_utf8[i] && (0x21..=0x7e).contains(&bytes[i])
                };
                if scrub && bytes[i] != b'*' {
                    bytes[i] = b'*';
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    first_pattern_in_stored(bytes, allowed).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::AWS_ACCESS_KEY_ID;
    use crate::scan::recovery_phrase::phrase_of;

    #[test]
    fn a_stored_rows_fields_are_read_each_by_itself_so_framing_hides_no_phrase() {
        #[derive(serde::Serialize)]
        struct Row {
            text: String,
            zz_raw: Vec<u8>,
            trailer: String,
        }
        let aws = format!("AKIA{}", "Q".repeat(16));
        // BIP39's public reference phrase of an entropy of zero bits, made from it: test data, no wallet.
        let phrase = phrase_of(&[0; 16]);
        let stored = |text: &str, raw: &[u8]| core_rows::form::encode(&Row { text: text.into(), zz_raw: raw.to_vec(), trailer: "a plain line".into() }).expect("a row encodes");
        assert_eq!(first_pattern_in(&stored(&phrase, b""), None), Some(RECOVERY_PHRASE), "the finder reads no framing");
        for text in [phrase.clone(), format!("{phrase}\nthe rest"), format!("the start:\n{phrase}")] {
            assert_eq!(first_pattern_in_stored(&stored(&text, b""), None), Some(RECOVERY_PHRASE), "{text}");
        }
        assert_eq!(first_pattern_in_stored(&stored("plain", aws.as_bytes()), None), Some(AWS_ACCESS_KEY_ID));
        assert_eq!(first_pattern_in_stored(&stored("plain", b"plain"), None), None);
        assert_eq!(first_pattern_in_stored(aws.as_bytes(), None), Some(AWS_ACCESS_KEY_ID), "bytes that are no stored form are read whole");
        // A positional body: a length byte before the text (`^` for 94 bytes) and a field after it.
        let positional = postcard::to_allocvec(&(format!("{phrase}."), 0u8, "a plain line")).expect("a row encodes");
        assert_eq!(first_pattern_in(&positional, None), Some(RECOVERY_PHRASE), "the finder reads no framing");
        assert_eq!(first_pattern_in_stored(&positional, None), Some(RECOVERY_PHRASE));
        let clean = postcard::to_allocvec(&("abandon abandon is prose", 0u8, "a plain line")).expect("a row encodes");
        assert_eq!(first_pattern_in_stored(&clean, None), None);
    }
}
