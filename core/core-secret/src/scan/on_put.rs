//! The scan of a pack's put (need SKILL-N4): the old engine scanned content at its write door
//! (`batch/secret_scan` in the old repository); here the Gate hands the content of a pack's put (a row's text
//! fields, a staged blob) to [`first_pattern_in`] and refuses the put with [`refused_for_pattern`] when it names a
//! pattern, so nothing is stored. The Owner may let ONE named pattern through with the risky Setting
//! [`KEY_SCAN_ALLOWS_PATTERN`], whose default [`SCAN_ALLOWS_NO_PATTERN`] lets none through.
//!
//! What this can NOT reach: no keystore, no row, no custody; it reads the bytes it is handed and answers a name of
//! [`PATTERNS`], never a byte of the content.

use super::recovery_phrase::phrase_in_bytes;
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
/// UTF-8 end a token as a space does, so a blob of any kind is read. Then the whole content is read once more, in
/// one pass, by the framing-blind finder of recovery phrases (`recovery_phrase::phrase_in_bytes`): a phrase is
/// named whatever framing (a length byte of any width, a list's separators, a letter glued to its edge) stands
/// around and between its words.
pub fn first_pattern_in(content: &[u8], allowed: Option<&Name>) -> Option<Name> {
    let mut start = 0;
    loop {
        let end = content.len().min(start + SCAN_WINDOW_BYTES);
        let text = String::from_utf8_lossy(&content[start..end]);
        if let Some(pattern) = spans(&text, end < content.len()).into_iter().map(|f| f.pattern).find(|p| Some(p) != allowed) {
            return Some(pattern);
        }
        if end == content.len() {
            let phrase = allowed != Some(&RECOVERY_PHRASE) && phrase_in_bytes(content.iter().copied());
            return phrase.then_some(RECOVERY_PHRASE);
        }
        start += SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
    }
}

/// The first pattern of [`PATTERNS`], other than `allowed`, in a row's body as the Store keeps it. The body is read
/// whole by [`first_pattern_in`], whose finder of recovery phrases reads no framing, so a phrase is named in a
/// positional body (`Draft::of`, whatever length byte or field stands around it), as a field of the stored form
/// (`core_rows::form`) and as a list of its words in either. A body in the stored form is decoded as well: each
/// string, each run of bytes and each list of small numbers (a run of bytes written without the adapter) is read by
/// itself, so its framing glues no byte to a key. Pure; it names a pattern, never a byte.
pub fn first_pattern_in_stored(stored: &[u8], allowed: Option<&Name>) -> Option<Name> {
    let record = stored.split_first().filter(|(version, _)| **version == core_rows::form::FORM_V1).and_then(|(_, mut rest)| {
        let value = rmpv::decode::read_value(&mut rest).ok()?;
        rest.is_empty().then_some(value)
    });
    let mut runs = Vec::new();
    record.iter().for_each(|record| text_runs(record, &mut runs));
    first_pattern_in(stored, allowed).or_else(|| runs.iter().find_map(|run| first_pattern_in(run, allowed)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::recovery_phrase::phrase_of;
    use crate::scan::{AWS_ACCESS_KEY_ID, GITHUB_TOKEN, PRIVATE_KEY_BLOCK, RECOVERY_PHRASE, SENSITIVE_ASSIGNMENT};

    /// Strings that only have a pattern's shape: a run of one letter after the prefix.
    fn aws_shaped() -> String {
        format!("AKIA{}", "Q".repeat(16))
    }
    fn github_shaped() -> String {
        format!("ghp_{}", "Q".repeat(36))
    }
    /// A private key block's frame around `body`, its label `<kind> PRIVATE KEY`, with its END line or open.
    fn framed(kind: &str, body: &str, end: bool) -> String {
        let label = format!("{kind}{}", " PRIVATE KEY");
        let close = if end { format!("-----END {label}-----\n") } else { String::new() };
        format!("-----{} {label}-----\n{body}{close}", "BEGIN")
    }

    /// The door of need SKILL-N4: content shaped like a key, as a row's text and as a blob that is not UTF-8,
    /// is named by its pattern, and the answer carries the name alone. Clean content passes.
    #[test]
    fn a_put_holding_a_key_shaped_string_is_named_by_its_pattern_in_text_and_in_a_blob() {
        let text = format!("the deploy note says {} for the bucket", aws_shaped());
        assert_eq!(first_pattern_in(text.as_bytes(), None), Some(AWS_ACCESS_KEY_ID));
        let mut blob = vec![0xff, 0x00, 0xc3, 0x28];
        blob.extend_from_slice(github_shaped().as_bytes());
        blob.extend_from_slice(&[0xfe, 0x80]);
        assert_eq!(first_pattern_in(&blob, None), Some(GITHUB_TOKEN));
        assert_eq!(first_pattern_in(b"a plain note about ask-me-anything and task-proj-alpha", None), None);
        assert_eq!(first_pattern_in(b"", None), None);
        let refusal = refused_for_pattern(&AWS_ACCESS_KEY_ID, "the body of the batch's row 0 in the table notes.note");
        assert_eq!(refusal.word, CONTENT_HOLDS_A_SECRET);
        let said = format!("{refusal:?}");
        assert!(said.contains(AWS_ACCESS_KEY_ID.as_str()) && said.contains(KEY_SCAN_ALLOWS_PATTERN.as_str()) && said.contains("row 0 in the table notes.note"));
        assert!(!said.contains(&aws_shaped()), "the refusal names no byte of the content");
    }

    /// The ceiling hides nothing: a value past the first window, and one across a window's edge, are found.
    #[test]
    fn a_key_past_the_first_window_or_across_a_windows_edge_is_found() {
        let step = SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
        for at in [SCAN_WINDOW_BYTES - 10, step - 10, 3 * SCAN_WINDOW_BYTES + 7] {
            let mut blob = vec![b' '; at];
            blob.extend_from_slice(aws_shaped().as_bytes());
            blob.extend_from_slice(&vec![b' '; SCAN_WINDOW_BYTES]);
            assert_eq!(first_pattern_in(&blob, None), Some(AWS_ACCESS_KEY_ID), "a value at byte {at}");
        }
    }

    /// MED 4 of the second reading: the Owner's one allowed pattern admits values of THAT pattern only; a value of
    /// another pattern inside or overlapping one of it is still named (a key framed as a private key block, a key
    /// further in the word a credential's name is assigned, a key inside a `github_pat_` token's run).
    #[test]
    fn the_owners_one_allowed_pattern_does_not_cover_a_value_of_another_inside_it() {
        let framed = framed("EC", &format!("{}\n", aws_shaped()), true);
        assert_eq!(first_pattern_in(framed.as_bytes(), None), Some(PRIVATE_KEY_BLOCK));
        assert_eq!(first_pattern_in(framed.as_bytes(), Some(&PRIVATE_KEY_BLOCK)), Some(AWS_ACCESS_KEY_ID));
        let assigned = format!("password = \"x7{}\"", aws_shaped());
        assert_eq!(first_pattern_in(assigned.as_bytes(), Some(&SENSITIVE_ASSIGNMENT)), Some(AWS_ACCESS_KEY_ID));
        let run = format!("github_pat_{}{}", "Q".repeat(70), aws_shaped());
        assert_eq!(first_pattern_in(run.as_bytes(), None), Some(GITHUB_TOKEN));
        assert_eq!(first_pattern_in(run.as_bytes(), Some(&GITHUB_TOKEN)), Some(AWS_ACCESS_KEY_ID));
    }

    /// MED 6 of the second reading: a private key block longer than a window's overlap whose BEGIN line stands in
    /// one window and its END line in a later one is still named; an open BEGIN at the content's end is not a block.
    #[test]
    fn a_private_key_block_longer_than_the_overlap_across_a_windows_edge_is_found() {
        let line = format!("{}\n", "Q".repeat(63));
        let body = line.repeat(20 * 1024 / line.len());
        let block = framed("RSA", &body, true);
        let mut blob = vec![b' '; 46 * 1024];
        blob.extend_from_slice(block.as_bytes());
        blob.resize(200 * 1024, b' ');
        assert_eq!(first_pattern_in(&blob, None), Some(PRIVATE_KEY_BLOCK));
        let open = format!("a page\n{}", framed("RSA", &body, false));
        assert_eq!(first_pattern_in(open.as_bytes(), None), None);
    }

    /// The Owner's one allowed pattern passes and every other is still named; the Setting is risky and allows none
    /// by default, and a value that is not a pattern's name allows none.
    #[test]
    fn the_owners_one_allowed_pattern_passes_and_every_other_is_still_named() {
        let both = format!("{} then {}", github_shaped(), aws_shaped());
        assert_eq!(first_pattern_in(both.as_bytes(), None), Some(GITHUB_TOKEN));
        assert_eq!(first_pattern_in(both.as_bytes(), Some(&GITHUB_TOKEN)), Some(AWS_ACCESS_KEY_ID));
        assert_eq!(first_pattern_in(github_shaped().as_bytes(), Some(&GITHUB_TOKEN)), None);
        let decl = scan_allows_pattern_key();
        assert_eq!(decl.set_by, core_decls::setting::SetBy::Risky);
        core_setting::KeyTable::build([(crate::policy::KEY_OWNER, decl.clone())]).expect("Setting's table of keys takes the declaration");
        assert_eq!(allowed_pattern_in_force(Some(&decl.default)), None);
        assert_eq!(allowed_pattern_in_force(Some(&decl.strictest)), None);
        assert_eq!(allowed_pattern_in_force(None), None);
        assert_eq!(allowed_pattern_in_force(Some(&Value::Name(Name::new("secret.scan.no_such_pattern")))), None);
        assert_eq!(allowed_pattern_in_force(Some(&Value::Text(PRIVATE_KEY_BLOCK.as_str().to_owned()))), None);
        assert_eq!(allowed_pattern_in_force(Some(&Value::Name(PRIVATE_KEY_BLOCK))), Some(PRIVATE_KEY_BLOCK));
    }

    /// HIGH 11 of the reading of c-secret-2: a row's stored body is read field by field, so a recovery phrase that
    /// is a text field's whole text, or its first or last words, is named, and a key in a list of byte numbers too;
    /// read as raw stored bytes, the framing around the field hides the same phrase.
    #[test]
    fn a_stored_rows_fields_are_read_each_by_itself_so_framing_hides_no_phrase() {
        #[derive(serde::Serialize)]
        struct Row {
            text: String,
            zz_raw: Vec<u8>,
            trailer: String,
        }
        // BIP39's public reference phrase of an entropy of zero bits, made from it: test data, no wallet.
        let phrase = phrase_of(&[0; 16]);
        let stored = |text: &str, raw: &[u8]| core_rows::form::encode(&Row { text: text.into(), zz_raw: raw.to_vec(), trailer: "a plain line".into() }).expect("a row encodes");
        assert_eq!(first_pattern_in(&stored(&phrase, b""), None), Some(RECOVERY_PHRASE), "the finder reads no framing");
        for text in [phrase.clone(), format!("{phrase}\nthe rest"), format!("the start:\n{phrase}")] {
            assert_eq!(first_pattern_in_stored(&stored(&text, b""), None), Some(RECOVERY_PHRASE), "{text}");
        }
        assert_eq!(first_pattern_in_stored(&stored("plain", aws_shaped().as_bytes()), None), Some(AWS_ACCESS_KEY_ID));
        assert_eq!(first_pattern_in_stored(&stored("plain", b"plain"), None), None);
        assert_eq!(first_pattern_in_stored(aws_shaped().as_bytes(), None), Some(AWS_ACCESS_KEY_ID), "bytes that are no stored form are read whole");
        // A positional body: a length byte before the text (`^` for 94 bytes) and a field after it.
        let positional = postcard::to_allocvec(&(format!("{phrase}."), 0u8, "a plain line")).expect("a row encodes");
        assert_eq!(first_pattern_in(&positional, None), Some(RECOVERY_PHRASE), "the finder reads no framing");
        assert_eq!(first_pattern_in_stored(&positional, None), Some(RECOVERY_PHRASE));
        let clean = postcard::to_allocvec(&("abandon abandon is prose", 0u8, "a plain line")).expect("a row encodes");
        assert_eq!(first_pattern_in_stored(&clean, None), None);
    }

    /// HIGH of the reading of c-gate-18: a recovery phrase in a positional body is named whatever printable byte
    /// stands before its length byte or after its last word: a text field, the last byte of an id, a number.
    #[test]
    fn a_positional_phrase_is_named_after_a_printable_field_an_id_or_a_number() {
        // BIP39's public test phrase of the entropy 7f7f..7f, made from it, 75 bytes: its length byte is the letter `K`.
        let phrase = phrase_of(&[0x7f; 16]);
        let phrase = phrase.as_str();
        let id = (1u8, [b'k'; 32]); // a stored id's 33 bytes, its last one printable
        let bodies = [
            postcard::to_allocvec(&("a title", phrase)),
            postcard::to_allocvec(&(id, phrase, b'z')),
            postcard::to_allocvec(&(65u32, phrase, "x")),
        ];
        for body in bodies {
            assert_eq!(first_pattern_in_stored(&body.expect("a row encodes"), None), Some(RECOVERY_PHRASE));
        }
    }

    /// The doors of the framing-blind finder (the reading of c-gate-18b, HIGH and MED 1): a phrase is named whatever
    /// framing stands around or between its words, and prose of list words whose checksum fails is not.
    #[test]
    fn a_phrase_is_named_whatever_framing_stands_around_or_between_its_words() {
        let named = |body: &[u8]| first_pattern_in_stored(body, None) == Some(RECOVERY_PHRASE);
        let encoded = |body: postcard::Result<Vec<u8>>| body.expect("a row encodes");
        let (p12, p24) = (phrase_of(&[0x3c; 16]), phrase_of(&[0x5a; 32]));
        // A text of 128 bytes or more (a two-byte length) ending with the phrase; the next field's length byte (`x`,
        // 120) and its first letter follow it, two printable bytes glued to the last word.
        let long = format!("{}{p12}", "a note that runs on ".repeat(5));
        assert!(long.len() >= 128);
        assert!(named(&encoded(postcard::to_allocvec(&(long.as_str(), "y".repeat(120))))));
        assert!(named(&encoded(postcard::to_allocvec(&(7u8, p24.as_str(), "y".repeat(120))))), "a 24-word phrase");
        // A list of its words: positional, in the stored form and as a JSON text.
        let words: Vec<&str> = p12.split(' ').collect();
        assert!(named(&encoded(postcard::to_allocvec(&("a title", &words, 3u8)))));
        assert!(named(&core_rows::form::encode(&("a title", &words)).expect("a row encodes")));
        assert!(named(format!("{{\"seed\":[\"{}\"]}}", words.join("\",\"")).as_bytes()));
        // After a length byte that is a lowercase letter, with a text ending in a letter before it.
        let lettered = (0..=255u8).map(|n| phrase_of(&[n; 20])).find(|p| (97..=122).contains(&p.len())).expect("a phrase of 97 to 122 bytes");
        assert!(named(&encoded(postcard::to_allocvec(&("a title", lettered.as_str(), "x")))));
        // Prose of list words whose checksum fails is not named; text around it is not a list word.
        let mut prose: Vec<&str> = words.clone();
        prose.swap(0, 1);
        let prose = format!("we said {} to them", prose.join(" "));
        assert_eq!(first_pattern_in_stored(&encoded(postcard::to_allocvec(&(prose.as_str(), 7u8))), None), None);
    }

    /// The LOW of the reading of c-gate-18b: a clean text body of 64 KiB is read by the finder in one pass, each
    /// byte once (counted, not timed), and nothing is named.
    #[test]
    fn a_clean_text_body_of_64_kib_is_read_once_by_the_finder() {
        let text = "the quick note of the day, filed at 10:42 by the clerk; ".repeat(64 * 1024 / 56 + 1);
        let body = postcard::to_allocvec(&(text.as_str(), 7u8)).expect("a row encodes");
        assert!(body.len() >= 64 * 1024);
        let mut reads = 0;
        assert!(!super::super::recovery_phrase::phrase_in_bytes(body.iter().copied().inspect(|_| reads += 1)));
        assert_eq!(reads, body.len(), "each byte is read once");
        assert_eq!(first_pattern_in_stored(&body, None), None);
    }
}
