//! The scan of a pack's put (need SKILL-N4): the old engine scanned content at its write door
//! (`batch/secret_scan` in the old repository); here the Gate hands the content of a pack's put (a row's text
//! fields, a staged blob) to [`first_pattern_in`] and refuses the put with [`refused_for_pattern`] when it names a
//! pattern, so nothing is stored. The Owner may let ONE named pattern through with the risky Setting
//! [`KEY_SCAN_ALLOWS_PATTERN`], whose default [`SCAN_ALLOWS_NO_PATTERN`] lets none through.
//!
//! What this can NOT reach: no keystore, no row, no custody; it reads the bytes it is handed and answers a name of
//! [`PATTERNS`], never a byte of the content.

use super::recovery_phrase::{framed_texts, phrase_in_bytes, phrase_on_its_lines};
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
/// one pass, by the finder of a phrase kept as a list of its words (`recovery_phrase::phrase_in_bytes`): words one
/// byte apart (a blank or a length byte), a letter glued to the list's outer edge read past.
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

/// The first pattern of [`PATTERNS`], other than `allowed`, in a row's body as the Store keeps it, by two readers
/// whose union is named (the rule of c-gate-18d). The body is read whole by [`first_pattern_in`] (every pattern, and
/// the finder of a phrase kept as a list of its words). A body in the stored form (`core_rows::form`) is decoded as
/// well: each string, each run of bytes and each list of small numbers is read by itself. And every span that a
/// postcard length of any width frames, that is UTF-8 and can hold a phrase, is read ALONE by the text reader of
/// recovery phrases (capitals, numbered lines, a JSON array of words), so no byte before its length or after its end
/// (a text, an id, a number, the next field's length) joins its words; a phrase found there is named when it stands
/// on its own lines. Pure; it names a pattern, never a byte.
pub fn first_pattern_in_stored(stored: &[u8], allowed: Option<&Name>) -> Option<Name> {
    let record = stored.split_first().filter(|(version, _)| **version == core_rows::form::FORM_V1).and_then(|(_, mut rest)| {
        let value = rmpv::decode::read_value(&mut rest).ok()?;
        rest.is_empty().then_some(value)
    });
    let mut runs = Vec::new();
    record.iter().for_each(|record| text_runs(record, &mut runs));
    let framed = || allowed != Some(&RECOVERY_PHRASE) && framed_texts(stored).any(phrase_on_its_lines);
    first_pattern_in(stored, allowed).or_else(|| runs.iter().find_map(|run| first_pattern_in(run, allowed))).or_else(|| framed().then_some(RECOVERY_PHRASE))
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

    /// Every layout a door of c-gate-18, 18b, 18c and 18d names, in one table: a phrase in a positional body (postcard,
    /// `Draft::of`), in the stored form and as a whole JSON body, each named by the union of the two readers; prose of
    /// list words whose checksum fails is not.
    #[test]
    fn a_recovery_phrase_is_named_in_every_named_layout_of_a_stored_body() {
        let to = |body: postcard::Result<Vec<u8>>| body.expect("a row encodes");
        // Made from entropy, so no phrase stands in this text. `p75` is 75 bytes: its length byte is the letter `K`.
        let (p75, p12, p24) = (phrase_of(&[0x7f; 16]), phrase_of(&[0x3c; 16]), phrase_of(&[0x5a; 32]));
        let words: Vec<&str> = p12.split(' ').collect();
        let capital = |w: &str| format!("{}{}", w[..1].to_ascii_uppercase(), &w[1..]);
        let first_capital = format!("{}{}", capital(words[0]), &p12[words[0].len()..]);
        let title_case: Vec<String> = words.iter().map(|w| capital(w)).collect();
        let numbered: String = words.iter().enumerate().map(|(i, w)| format!("{}. {w}\n", i + 1)).collect();
        let json = format!("{{\"seed\":[\"{}\"]}}", words.join("\", \""));
        // A text of 128 bytes or more (a two-byte length) closed by the phrase on its own line; the next field's length
        // byte (`x`, 120) and its first letter follow it, two printable bytes glued to the last word.
        let long = format!("{}\n{p12}", "a note that runs on ".repeat(5));
        assert!(long.len() >= 128);
        let lettered = (0..=255u8).map(|n| phrase_of(&[n; 20])).find(|p| (97..=122).contains(&p.len())).expect("a phrase of 97 to 122 bytes");
        let id = (1u8, [b'k'; 32]); // a stored id's 33 bytes, its last one printable
        let layouts: Vec<(&str, Vec<u8>)> = vec![
            ("after a text field", to(postcard::to_allocvec(&("a title", &p75)))),
            ("after an id whose last byte is printable", to(postcard::to_allocvec(&(id, &p75, b'z')))),
            ("after a number", to(postcard::to_allocvec(&(65u32, &p75, "x")))),
            ("a text of 128 bytes or more ending with the phrase, two printable bytes after", to(postcard::to_allocvec(&(&long, "y".repeat(120))))),
            ("a 24-word phrase, two printable bytes after", to(postcard::to_allocvec(&(7u8, &p24, "y".repeat(120))))),
            ("after a letter length byte, a letter before it", to(postcard::to_allocvec(&("a title", &lettered, "x")))),
            ("a capital first letter", to(postcard::to_allocvec(&("a title", &first_capital, "a plain line")))),
            ("Title Case", to(postcard::to_allocvec(&("a title", title_case.join(" "), "a plain line")))),
            ("UPPER CASE", to(postcard::to_allocvec(&(7u8, p12.to_ascii_uppercase(), "a plain line")))),
            ("numbered lines", to(postcard::to_allocvec(&(7u8, &numbered, "a plain line")))),
            ("a JSON array inside a text", to(postcard::to_allocvec(&("a title", &json, 3u8)))),
            ("a JSON object as the whole body", json.clone().into_bytes()),
            ("a positional list of words", to(postcard::to_allocvec(&("a title", &words, 3u8)))),
            ("a positional list of words in Title Case", to(postcard::to_allocvec(&("a title", &title_case, "zz")))),
            ("a positional list of 24 words", to(postcard::to_allocvec(&(7u8, p24.split(' ').collect::<Vec<_>>())))),
            ("a list of words in the stored form", core_rows::form::encode(&("a title", &words)).expect("a row encodes")),
        ];
        let missed: Vec<&str> = layouts.iter().filter(|(_, body)| first_pattern_in_stored(body, None) != Some(RECOVERY_PHRASE)).map(|(name, _)| *name).collect();
        assert!(missed.is_empty(), "layouts not named: {missed:?}");
        // Prose of list words whose checksum fails is not named; text around it is not a list word.
        let mut prose = words.clone();
        prose.swap(0, 1);
        let prose = format!("we said {} to them", prose.join(" "));
        assert_eq!(first_pattern_in_stored(&to(postcard::to_allocvec(&(prose.as_str(), 7u8))), None), None);
    }

    /// The false refusals the reader's port measured (the reading of c-gate-18c, MED), counted here: a row of tags,
    /// `N` words drawn from the list, joined by `", "` or `" "`, 400 rows each. A 12-word list is a phrase when its
    /// checksum holds (1 in 16 by BIP39, the floor): the readers refuse exactly those rows and no other. A longer list
    /// is no phrase: at most 3 in 100 are refused.
    #[test]
    fn a_row_of_list_words_as_tags_is_refused_no_more_often_than_the_checksum_allows() {
        use sha2::{Digest, Sha256};
        let draw = |seed: [u16; 4]| {
            let digest = Sha256::digest(seed.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>());
            super::super::wordlist::WORDS[usize::from(u16::from_be_bytes([digest[0], digest[1]]) & 0x7ff)]
        };
        let mut rates = Vec::new();
        for (kind, joint) in [(0u16, ", "), (1, " ")] {
            for n in [12u16, 20, 30, 60] {
                let (mut refused, mut floor) = (0, 0);
                for row in 0..400u16 {
                    let tags: Vec<&str> = (0..n).map(|i| draw([kind, n, row, i])).collect();
                    let body = postcard::to_allocvec(&("tags", tags.join(joint))).expect("a row encodes");
                    let named = first_pattern_in_stored(&body, None) == Some(RECOVERY_PHRASE);
                    let is_a_phrase = n == 12 && !super::super::recovery_phrase::recovery_phrases(&tags.join(" ")).is_empty();
                    (refused, floor) = (refused + usize::from(named), floor + usize::from(is_a_phrase));
                    assert!(n != 12 || named == is_a_phrase, "tags joined by {joint:?}, N = 12, row {row}: refused {named}, a phrase {is_a_phrase}");
                }
                eprintln!("false refusals, tags joined by {joint:?}, N = {n}: {refused} in 400 (rows whose checksum holds: {floor})");
                rates.push((joint, n, refused));
            }
        }
        for (joint, n, refused) in rates {
            assert!(n == 12 || refused <= 12, "tags joined by {joint:?}, N = {n}: {refused} in 400 refused");
        }
    }

    /// The cost of the framed reader (the reading of c-gate-18c, LOW), counted and not timed: of a clean text body of
    /// 64 KiB the text reader reads about one pass (its framed text, once); no span its letters frame can hold a
    /// phrase. Nothing is named.
    #[test]
    fn a_clean_text_body_of_64_kib_costs_one_read_of_its_framed_text() {
        let text = "the quick note of the day, filed at 10:42 by the clerk; ".repeat(64 * 1024 / 56 + 1);
        let body = postcard::to_allocvec(&(text.as_str(), 7u8)).expect("a row encodes");
        assert!(body.len() >= 64 * 1024);
        // Its three-byte length frames the text; the last two of those bytes, read as a two-byte length, frame its
        // first 512 bytes. No other span is read.
        let spans: Vec<usize> = framed_texts(&body).map(str::len).collect();
        assert_eq!(spans, [text.len(), 512], "the text, and the piece its length's last two bytes frame");
        assert!(spans.iter().sum::<usize>() < 2 * body.len(), "about one pass");
        assert_eq!(first_pattern_in_stored(&body, None), None);
    }
}
