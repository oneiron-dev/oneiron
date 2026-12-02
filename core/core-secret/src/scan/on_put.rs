//! The scan of a pack's put (need SKILL-N4): the old engine scanned content at its write door
//! (`batch/secret_scan` in the old repository); here the Gate hands the content of a pack's put (a row's text
//! fields, a staged blob) to [`first_pattern_in`] and refuses the put with [`refused_for_pattern`] when it names a
//! pattern, so nothing is stored. The Owner may let ONE named pattern through with the risky Setting
//! [`KEY_SCAN_ALLOWS_PATTERN`], whose default [`SCAN_ALLOWS_NO_PATTERN`] lets none through.
//!
//! What this can NOT reach: no keystore, no row, no custody; it reads the bytes it is handed and answers a name of
//! [`PATTERNS`], never a byte of the content.

use super::{PATTERNS, find};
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
/// only, never the bytes it matched. Pure. One read holds at most [`SCAN_WINDOW_BYTES`]; longer content is read
/// whole, window after window, each sharing [`SCAN_WINDOW_OVERLAP_BYTES`] with the one before. Bytes that are not
/// UTF-8 end a token as a space does, so a blob of any kind is read.
pub fn first_pattern_in(content: &[u8], allowed: Option<&Name>) -> Option<Name> {
    let mut start = 0;
    loop {
        let end = content.len().min(start + SCAN_WINDOW_BYTES);
        let text = String::from_utf8_lossy(&content[start..end]);
        if let Some(pattern) = find(&text).into_iter().map(|f| f.pattern).find(|p| Some(p) != allowed) {
            return Some(pattern);
        }
        if end == content.len() {
            return None;
        }
        start += SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
    }
}

/// The refusal of a put whose content holds a value of `pattern`: Secret's word, the pattern's name and the Setting
/// that would let that one pattern through. It names no byte of the content.
pub fn refused_for_pattern(pattern: &Name) -> Refusal {
    let why = format!("the content holds a value of the pattern {pattern}, so nothing of the put is stored");
    refused_by_setting(CONTENT_HOLDS_A_SECRET, KEY_SCAN_ALLOWS_PATTERN, &why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{AWS_ACCESS_KEY_ID, GITHUB_TOKEN, PRIVATE_KEY_BLOCK};

    /// Strings that only have a pattern's shape: a run of one letter after the prefix.
    fn aws_shaped() -> String {
        format!("AKIA{}", "Q".repeat(16))
    }
    fn github_shaped() -> String {
        format!("ghp_{}", "Q".repeat(36))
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
        let refusal = refused_for_pattern(&AWS_ACCESS_KEY_ID);
        assert_eq!(refusal.word, CONTENT_HOLDS_A_SECRET);
        let said = format!("{refusal:?}");
        assert!(said.contains(AWS_ACCESS_KEY_ID.as_str()) && said.contains(KEY_SCAN_ALLOWS_PATTERN.as_str()));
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
}
