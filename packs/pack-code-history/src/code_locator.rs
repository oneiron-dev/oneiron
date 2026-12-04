// PORTED FROM crates/oneiron/src/anchored_annotation/code_units.rs @ fc850abbb26
//! The locator of a span of code (FIX 7905): the commit, the file's path there, the file's content hash and a
//! character span over the file's decoded text, counted as a plain-text span is. The words read from the bytes
//! the hash names, so a locator whose commit the tree has moved past still reads them. When the tree moves to a
//! new commit, a span keeps its place on the same bytes, or moves with the text diff of the two files.
//!
//! A stored span counts characters of the owner's text, the file's stored bytes (FIX 22109). A reader whose
//! sight masks the file reads and sends spans in the text it reads; [`CodeSpace`] translates between the two.
//! Reading the bytes, the sight and the withheld paths are the spine's; this module takes them as values.

use serde::{Deserialize, Serialize};

use crate::code_refusal::CodeRefusal;

/// The length of a commit hash in lowercase hex.
pub const COMMIT_HASH_HEX_LEN: usize = 40;
/// The length of a vault tree's hash (32 bytes) in lowercase hex: a locator may name a vault's tree by it.
pub const VAULT_TREE_HASH_HEX_LEN: usize = 64;
/// The longest path a locator names, in bytes (a locator's text bound, shorter than a tree's path bound).
pub const LOCATOR_PATH_MAX_BYTES: usize = 1024;
/// The text a reader whose sight is refused a sealed file reads in its place: it holds no offset of the file.
pub const SEALED_FILE_PLACEHOLDER: &[u8] = b"[sealed file: reveal required]\n";

/// A span of one file at one commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLocator {
    commit: String,
    path: String,
    file_hash: [u8; 32],
    char_start: u64,
    char_end: u64,
}

impl CodeLocator {
    /// A locator over `path` at `commit`, whose bytes hash to `file_hash`, from character `char_start` to
    /// `char_end`.
    ///
    /// # Errors
    /// A commit that is not 40 lowercase hex characters (Git's) nor 64 (a vault tree's hash), a path empty or longer than
    /// [`LOCATOR_PATH_MAX_BYTES`], an inverted span.
    pub fn new(
        commit: impl Into<String>,
        path: impl Into<String>,
        file_hash: [u8; 32],
        char_start: u64,
        char_end: u64,
    ) -> Result<CodeLocator, CodeRefusal> {
        let (commit, path) = (commit.into(), path.into());
        let is = |len: usize| core_pack_api::base::hex::is_lower_hex(&commit, Some(len));
        if !is(COMMIT_HASH_HEX_LEN) && !is(VAULT_TREE_HASH_HEX_LEN) {
            return Err(CodeRefusal::InvalidLocator("code locator commit is not 40 lowercase hex characters, nor a vault tree's 64"));
        }
        if path.is_empty() || path.len() > LOCATOR_PATH_MAX_BYTES {
            return Err(CodeRefusal::InvalidLocator("code locator path is empty or too long"));
        }
        if char_start > char_end {
            return Err(CodeRefusal::InvalidLocator("code locator char span is inverted"));
        }
        Ok(CodeLocator { commit, path, file_hash, char_start, char_end })
    }

    /// A locator whose file hash is spelled as 64 lowercase hex characters, as the old locator held it.
    ///
    /// # Errors
    /// As [`CodeLocator::new`], and a hash that is not 64 lowercase hex characters.
    pub fn with_hex_hash(
        commit: impl Into<String>,
        path: impl Into<String>,
        file_hash_hex: &str,
        char_start: u64,
        char_end: u64,
    ) -> Result<CodeLocator, CodeRefusal> {
        let hash = core_pack_api::base::hex::decode::<32>(file_hash_hex)
            .ok_or(CodeRefusal::InvalidLocator("code locator file_hash is not 64 lowercase hex characters"))?;
        CodeLocator::new(commit, path, hash, char_start, char_end)
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn file_hash(&self) -> [u8; 32] {
        self.file_hash
    }
    pub fn file_hash_hex(&self) -> String {
        core_pack_api::base::hex::encode(&self.file_hash)
    }
    pub fn char_span(&self) -> (u64, u64) {
        (self.char_start, self.char_end)
    }

    /// This locator with its span moved to `start..end`; `None` when inverted.
    pub fn with_char_span(&self, start: u64, end: u64) -> Option<CodeLocator> {
        CodeLocator::new(self.commit.clone(), self.path.clone(), self.file_hash, start, end).ok()
    }
}

/// The text of a file's bytes: UTF-8, with a leading byte-order mark left out. `None` for bytes that are not
/// UTF-8.
pub fn decoded_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    Some(text.strip_prefix('\u{feff}').unwrap_or(text))
}

/// The whole-file unit of the file `bytes` hold at `commit` and `path`: a span over all of its decoded text.
/// `None` when the bytes are not text or the locator refuses the commit or the path.
pub fn whole_file_locator(commit: &str, path: &str, file_hash: [u8; 32], bytes: &[u8]) -> Option<CodeLocator> {
    let text = decoded_text(bytes)?;
    CodeLocator::new(commit, path, file_hash, 0, text.chars().count() as u64).ok()
}

/// How one file's offsets translate between the owner's text and a sight's (FIX 22109). A masked copy keeps the
/// file's byte length and every byte outside a mark, and writes one ASCII filler byte for each marked byte, so
/// one byte position names the same place in both texts. A multibyte character inside a mark reads as several
/// filler characters, which moves every later character offset; a placeholder holds no text a locator names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeSpace {
    /// The sight reads the owner's bytes: an offset is the same in both.
    Same,
    /// Both texts decode, each without a leading byte-order mark, and hold the same number of bytes.
    Bytewise { raw: String, shown: String },
    /// A placeholder, a length mismatch or bytes that do not decode: no offset translates.
    Unmappable,
}

impl CodeSpace {
    /// The space between `raw`, a file's stored bytes, and `shown`, the bytes a sight reads of the same file.
    /// The owner's own sight is [`CodeSpace::Same`]; a file whose stored bytes are gone is
    /// [`CodeSpace::Unmappable`] (the caller knows both before it asks).
    pub fn between(raw: &[u8], shown: &[u8]) -> CodeSpace {
        if raw == shown {
            return CodeSpace::Same;
        }
        if shown == SEALED_FILE_PLACEHOLDER || raw.len() != shown.len() {
            return CodeSpace::Unmappable;
        }
        match (decoded_text(raw), decoded_text(shown)) {
            (Some(raw), Some(shown)) if raw.len() == shown.len() => {
                CodeSpace::Bytewise { raw: raw.to_owned(), shown: shown.to_owned() }
            }
            _ => CodeSpace::Unmappable,
        }
    }

    pub fn is_unmappable(&self) -> bool {
        matches!(self, CodeSpace::Unmappable)
    }

    /// Raw character `at` as a character of the shown text. `None` past the text, or where its byte falls
    /// inside a shown character.
    pub fn raw_to_shown(&self, at: u64) -> Option<u64> {
        match self {
            CodeSpace::Same => Some(at),
            CodeSpace::Bytewise { raw, shown } => {
                let byte = char_byte(raw, at)?;
                shown.is_char_boundary(byte).then(|| char_count(&shown[..byte]))
            }
            CodeSpace::Unmappable => None,
        }
    }

    /// Shown character `at` as the raw character a span starts at: a byte inside a multibyte raw character,
    /// which only a mark covers, rounds down to that character's start. `None` past the text.
    pub fn shown_to_raw_start(&self, at: u64) -> Option<u64> {
        self.shown_to_raw(at, false)
    }

    /// Shown character `at` as the raw character a span ends at: rounds up to that character's end.
    pub fn shown_to_raw_end(&self, at: u64) -> Option<u64> {
        self.shown_to_raw(at, true)
    }

    fn shown_to_raw(&self, at: u64, round_up: bool) -> Option<u64> {
        match self {
            CodeSpace::Same => Some(at),
            CodeSpace::Bytewise { raw, shown } => {
                let byte = char_byte(shown, at)?;
                let byte = if round_up { raw.ceil_char_boundary(byte) } else { raw.floor_char_boundary(byte) };
                Some(char_count(&raw[..byte]))
            }
            CodeSpace::Unmappable => None,
        }
    }

    /// A raw span in the shown text.
    pub fn shown_span(&self, start: u64, end: u64) -> Option<(u64, u64)> {
        Some((self.raw_to_shown(start)?, self.raw_to_shown(end)?))
    }

    /// A shown span in the raw text: its start rounds down and its end up, so a span that meets a multibyte
    /// character inside a mark covers that whole character.
    pub fn raw_span(&self, start: u64, end: u64) -> Option<(u64, u64)> {
        Some((self.shown_to_raw_start(start)?, self.shown_to_raw_end(end)?))
    }

    /// The stored locator `raw` in the shown text; `None` when its span does not translate.
    pub fn shown_locator(&self, raw: &CodeLocator) -> Option<CodeLocator> {
        let (start, end) = self.shown_span(raw.char_start, raw.char_end)?;
        raw.with_char_span(start, end)
    }

    /// The locator `shown`, read in the shown text, in the raw text, as [`Self::raw_span`] moves its span.
    pub fn raw_locator(&self, shown: &CodeLocator) -> Option<CodeLocator> {
        let (start, end) = self.raw_span(shown.char_start, shown.char_end)?;
        shown.with_char_span(start, end)
    }
}

/// The words under `locator` in `bytes` (the text the reader's sight reads); `None` past the text or when the
/// bytes are not text.
pub fn words_at(bytes: &[u8], locator: &CodeLocator) -> Option<String> {
    let text = decoded_text(bytes)?;
    let start = char_byte(text, locator.char_start)?;
    let end = char_byte(text, locator.char_end)?;
    text.get(start..end).map(str::to_owned)
}

/// What becomes of a locator when its repository's tree moves to `commit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocatorRebind {
    /// The locator is at `commit` already: nothing moves.
    Unmoved,
    /// The same bytes are at the path in the new tree: the span is kept at the new commit.
    Kept(CodeLocator),
    /// Other bytes are at the path: the span moves by the text diff of `before` to `after` (the plain-text
    /// span's rule, which the caller runs), then [`rebound_after_text_diff`] makes the locator.
    MoveByTextDiff { before: [u8; 32], after: [u8; 32] },
    /// The new tree lacks or withholds the path.
    Drifted,
}

/// The place of `locator` in the tree at `commit`, given the hash the new tree holds at its path (`None` when
/// the tree lacks or withholds the path).
pub fn rebind_locator(locator: &CodeLocator, commit: &str, hash_at_path: Option<[u8; 32]>) -> LocatorRebind {
    if locator.commit == commit {
        return LocatorRebind::Unmoved;
    }
    let Some(hash) = hash_at_path else {
        return LocatorRebind::Drifted;
    };
    if hash == locator.file_hash {
        return CodeLocator::new(commit, locator.path.clone(), hash, locator.char_start, locator.char_end)
            .map_or(LocatorRebind::Drifted, LocatorRebind::Kept);
    }
    LocatorRebind::MoveByTextDiff { before: locator.file_hash, after: hash }
}

/// The locator at `commit` over the file `after` after the text diff moved its span to `moved`; `None` (it
/// drifts) when no character of the span survived or either file did not read as text.
pub fn rebound_after_text_diff(
    locator: &CodeLocator,
    commit: &str,
    after: [u8; 32],
    moved: Option<(u64, u64)>,
) -> Option<CodeLocator> {
    let (start, end) = moved?;
    CodeLocator::new(commit, locator.path.clone(), after, start, end).ok()
}

/// The byte character `at` starts at in `text`, or the text's length when `at` is its character count.
fn char_byte(text: &str, at: u64) -> Option<usize> {
    let at = usize::try_from(at).ok()?;
    text.char_indices().map(|(byte, _)| byte).chain(std::iter::once(text.len())).nth(at)
}

fn char_count(text: &str) -> u64 {
    text.chars().count() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    const OTHER: &str = "89abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_locator_names_a_lowercase_commit_a_bounded_path_and_an_ordered_span() {
        let hash = [7u8; 32];
        let locator = CodeLocator::new(COMMIT, "src/a.rs", hash, 2, 5).unwrap();
        assert_eq!(CodeLocator::with_hex_hash(COMMIT, "src/a.rs", &locator.file_hash_hex(), 2, 5).unwrap(), locator);
        assert!(CodeLocator::new(COMMIT.to_uppercase(), "a", hash, 0, 0).is_err());
        assert!(CodeLocator::new(&COMMIT[1..], "a", hash, 0, 0).is_err());
        assert!(CodeLocator::new(COMMIT, "", hash, 0, 0).is_err());
        assert!(CodeLocator::new(COMMIT, "a".repeat(LOCATOR_PATH_MAX_BYTES + 1), hash, 0, 0).is_err());
        assert!(CodeLocator::new(COMMIT, "a".repeat(LOCATOR_PATH_MAX_BYTES), hash, 0, 0).is_ok());
        assert!(CodeLocator::new(COMMIT, "a", hash, 3, 2).is_err());
        assert!(CodeLocator::with_hex_hash(COMMIT, "a", &"AB".repeat(32), 0, 0).is_err());
    }

    /// The lead's ruling on L3: a locator names a Git commit (40 lowercase hex) or a vault tree's hash (64).
    #[test]
    fn a_locator_names_a_vault_trees_hash_by_its_64_lowercase_hex_characters_and_no_other_length() {
        let vault_tree = "0123456789abcdef".repeat(4);
        let locator = CodeLocator::new(vault_tree.as_str(), "src/a.rs", [7u8; 32], 2, 5).expect("a vault tree's hash");
        assert_eq!(CodeLocator::with_hex_hash(vault_tree.as_str(), "src/a.rs", &locator.file_hash_hex(), 2, 5).unwrap(), locator);
        assert!(CodeLocator::new(vault_tree.to_uppercase(), "a", [7u8; 32], 0, 0).is_err());
        for other in [39, 41, 63, 65] {
            assert!(CodeLocator::new("a".repeat(other), "a", [7u8; 32], 0, 0).is_err(), "{other} characters");
        }
    }

    #[test]
    fn the_whole_file_unit_counts_characters_without_the_byte_order_mark() {
        let bytes = "\u{feff}héllo".as_bytes();
        let unit = whole_file_locator(COMMIT, "a.txt", [1; 32], bytes).unwrap();
        assert_eq!(unit.char_span(), (0, 5));
        assert_eq!(words_at(bytes, &unit).as_deref(), Some("héllo"));
        assert!(whole_file_locator(COMMIT, "a.bin", [1; 32], &[0xff, 0xfe, 0x00]).is_none());
    }

    /// FIX 22109: a span stored in the owner's text translates to a masked sight's text and back; a
    /// multibyte character inside a mark widens a span that meets it to the whole character.
    #[test]
    fn a_span_translates_between_the_owner_text_and_a_masked_copy() {
        let raw = "ab€cd"; // `€` is three bytes; the mask writes three filler bytes.
        let shown = "ab***cd";
        let space = CodeSpace::between(raw.as_bytes(), shown.as_bytes());
        assert!(matches!(space, CodeSpace::Bytewise { .. }));
        // `c` is raw character 3, shown character 5.
        assert_eq!(space.raw_to_shown(3), Some(5));
        assert_eq!(space.shown_to_raw_start(5), Some(3));
        // Shown character 3 (the second filler) is inside `€`: a start rounds down, an end up.
        assert_eq!(space.raw_span(3, 4), Some((2, 3)));
        let stored = CodeLocator::new(COMMIT, "a", [0; 32], 3, 5).unwrap();
        let in_shown = space.shown_locator(&stored).unwrap();
        assert_eq!(in_shown.char_span(), (5, 7));
        assert_eq!(words_at(shown.as_bytes(), &in_shown).as_deref(), Some("cd"));
        assert_eq!(space.raw_locator(&in_shown), Some(stored));
        assert_eq!(space.raw_to_shown(99), None);
    }

    #[test]
    fn a_placeholder_or_a_length_change_translates_nothing() {
        assert_eq!(CodeSpace::between(b"abc", b"abc"), CodeSpace::Same);
        assert!(CodeSpace::between(b"some file bytes", SEALED_FILE_PLACEHOLDER).is_unmappable());
        assert!(CodeSpace::between(b"abc", b"abcd").is_unmappable());
        assert!(CodeSpace::between(&[0xff, 0x00], b"ab").is_unmappable());
        assert_eq!(CodeSpace::Unmappable.shown_span(0, 1), None);
    }

    /// A tree that moves: the same bytes keep the span; other bytes move it by the text diff; a missing or
    /// withheld path drifts; a locator already at the commit does not move.
    #[test]
    fn a_span_follows_its_file_to_a_new_commit() {
        let locator = CodeLocator::new(COMMIT, "a.rs", [1; 32], 2, 4).unwrap();
        assert_eq!(rebind_locator(&locator, COMMIT, Some([1; 32])), LocatorRebind::Unmoved);
        assert_eq!(rebind_locator(&locator, OTHER, None), LocatorRebind::Drifted);
        let LocatorRebind::Kept(kept) = rebind_locator(&locator, OTHER, Some([1; 32])) else { panic!() };
        assert_eq!((kept.commit(), kept.char_span()), (OTHER, (2, 4)));
        assert_eq!(
            rebind_locator(&locator, OTHER, Some([2; 32])),
            LocatorRebind::MoveByTextDiff { before: [1; 32], after: [2; 32] }
        );
        let moved = rebound_after_text_diff(&locator, OTHER, [2; 32], Some((5, 7))).unwrap();
        assert_eq!((moved.file_hash(), moved.char_span()), ([2; 32], (5, 7)));
        assert_eq!(rebound_after_text_diff(&locator, OTHER, [2; 32], None), None);
    }
}
