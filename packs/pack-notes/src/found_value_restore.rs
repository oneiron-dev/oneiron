// PORTED FROM crates/oneiron/src/note/found_key_restore.rs @ fc850abbb26
//! A found value put back (#7904, #7876): when the Owner rules a value Secret masked "not a
//! secret", the value goes back wherever its handle stands, in the note's text, its title and each
//! open fork, as edits at known offsets with no diff over the text, so every other character keeps
//! its identity and the anchors on it (FIX 6144; FIX 10930 is the ruling person's stamp, which is
//! the act's). Also ported from `crates/oneiron/src/note/document/splice.rs` (`splice_values`).
//!
//! The old `handle_edits` counted the characters before each match from the start of the text, a
//! scan quadratic in the text; here one running count serves every match.

use std::ops::Range;

/// The most (handle, value) pairs one restore takes.
pub const RESTORE_PAIRS_MAX: usize = 256;

/// One edit that puts the value where a handle stood: delete `bytes` (or, in characters, `chars`)
/// of the text as it was, insert `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreEdit {
    pub bytes: Range<usize>,
    pub chars: Range<usize>,
    pub insert: String,
}

/// Why a restore is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreRefusal {
    /// A handle is empty: it would stand at every place of the text.
    HandleEmpty,
    /// More pairs than [`RESTORE_PAIRS_MAX`].
    TooManyPairs,
    /// The ruled value is not UTF-8 text: it cannot stand in a note's text.
    ValueNotText,
}

/// What the ruling changes in one note: the edits of its text (the last place first) and its new
/// title, each only when it holds the handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRestore {
    pub body_edits: Vec<RestoreEdit>,
    pub title: Option<String>,
}

/// The note's part of a ruling: `None` when neither its text nor its title holds the handle (the
/// note is left as it is, no write). The value must be UTF-8 text.
pub fn note_restore(body: &str, title: Option<&str>, handle: &str, value: &[u8]) -> Result<Option<NoteRestore>, RestoreRefusal> {
    let value = std::str::from_utf8(value).map_err(|_| RestoreRefusal::ValueNotText)?;
    let body_edits = value_restore_edits(body, handle, value)?;
    let title = title.filter(|title| title.contains(handle)).map(|title| title.replace(handle, value));
    Ok((!body_edits.is_empty() || title.is_some()).then_some(NoteRestore { body_edits, title }))
}

/// The edits that put `value` at each place `text` holds `handle`, as `str::replace` finds them,
/// the last place first, so each applies to the text as the edits after it left it.
pub fn value_restore_edits(text: &str, handle: &str, value: &str) -> Result<Vec<RestoreEdit>, RestoreRefusal> {
    if handle.is_empty() {
        return Err(RestoreRefusal::HandleEmpty);
    }
    let handle_chars = handle.chars().count();
    let (mut counted_bytes, mut counted_chars) = (0, 0);
    let mut edits: Vec<RestoreEdit> = text
        .match_indices(handle)
        .map(|(at, _)| {
            counted_chars += text[counted_bytes..at].chars().count();
            counted_bytes = at;
            RestoreEdit { bytes: at..at + handle.len(), chars: counted_chars..counted_chars + handle_chars, insert: value.to_owned() }
        })
        .collect();
    edits.reverse();
    Ok(edits)
}

/// `text` with, for each `(handle, value)` of `pairs` in turn, the value at each place the text then
/// holds the handle: what the edits of [`value_restore_edits`], applied pair by pair, leave.
pub fn restore_values(text: &str, pairs: &[(&str, &str)]) -> Result<String, RestoreRefusal> {
    if pairs.len() > RESTORE_PAIRS_MAX {
        return Err(RestoreRefusal::TooManyPairs);
    }
    let mut text = text.to_owned();
    for &(handle, value) in pairs {
        if handle.is_empty() {
            return Err(RestoreRefusal::HandleEmpty);
        }
        text = text.replace(handle, value);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, edits: &[RestoreEdit]) -> String {
        let mut out = text.to_owned();
        for edit in edits {
            out.replace_range(edit.bytes.clone(), &edit.insert);
        }
        out
    }

    #[test]
    fn issue_7876_the_value_goes_back_wherever_its_handle_stands() {
        let text = "é key ⟦h1⟧ and ⟦h1⟧.";
        let edits = value_restore_edits(text, "⟦h1⟧", "stand-in-value-0001").unwrap();
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[1].chars, 6..10, "characters, not bytes, before the first handle");
        assert_eq!(apply(text, &edits), "é key stand-in-value-0001 and stand-in-value-0001.");
        assert_eq!(restore_values(text, &[("⟦h1⟧", "v")]).unwrap(), "é key v and v.");
        assert_eq!(value_restore_edits(text, "", "v"), Err(RestoreRefusal::HandleEmpty));
        assert_eq!(restore_values(text, &vec![("a", "b"); 257]), Err(RestoreRefusal::TooManyPairs));
        let plan = note_restore(text, Some("about ⟦h1⟧"), "⟦h1⟧", b"v").unwrap().unwrap();
        assert_eq!((plan.body_edits.len(), plan.title.as_deref()), (2, Some("about v")), "the title takes the value too");
        assert_eq!(note_restore("plain", Some("plain"), "⟦h1⟧", b"v"), Ok(None), "nothing holds the handle: no write");
        assert_eq!(note_restore(text, None, "⟦h1⟧", &[0xff]), Err(RestoreRefusal::ValueNotText));
    }

    proptest::proptest! {
        #[test]
        fn fix_6144_edits_match_replace_and_count_characters(text in "[aé⟦⟧h1 ]{0,40}", value in "[xé]{0,4}") {
            let edits = value_restore_edits(&text, "⟦h1⟧", &value).unwrap();
            proptest::prop_assert_eq!(apply(&text, &edits), text.replace("⟦h1⟧", &value));
            for edit in &edits {
                proptest::prop_assert_eq!(text[..edit.bytes.start].chars().count(), edit.chars.start);
            }
        }
    }
}
