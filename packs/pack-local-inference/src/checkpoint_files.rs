// PORTED FROM crates/oneiron-server/src/embedder/local/checkpoint.rs (lines 37-58, 113-128) @ fc850abbb26
//! The files of a pinned checkpoint (a model trained in the vault, reached by hash): every name a relative path of
//! plain parts, the weights in safetensors, no name twice, and each file's length and hash the pin's before it is
//! loaded. Loaded only when every file matches.
//!
//! Not kept: the hash itself (the spine hands the held file's digest in: hashing is one place), the temporary folder
//! and the reads (the organ's).

use std::collections::BTreeSet;

/// Ceiling on the files of one checkpoint (the pin row chooses them).
pub const CHECKPOINT_FILES_AT_MOST: usize = 4096;

/// What a file of a checkpoint is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointFileKind {
    Weights,
    Other,
}

/// Why a checkpoint's files are not loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointRefusal {
    /// A name is not relative, holds a control character or a backslash, has an empty, `.` or `..` part, or names
    /// weights that are not `.safetensors`.
    NameNotPlain,
    /// Two files of one name.
    DuplicateName,
    /// More than [`CHECKPOINT_FILES_AT_MOST`] files.
    TooManyFiles,
    /// A held file's length or hash is not the pin's.
    ContentMismatch,
}

/// One file's name rule.
pub fn check_checkpoint_file_name(name: &str, kind: CheckpointFileKind) -> Result<(), CheckpointRefusal> {
    let not_plain = name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
        || (kind == CheckpointFileKind::Weights && !name.ends_with(".safetensors"));
    if not_plain { Err(CheckpointRefusal::NameNotPlain) } else { Ok(()) }
}

/// Every file's name rule, in order, and no name twice.
pub fn check_checkpoint_file_names<'a>(
    files: impl IntoIterator<Item = (&'a str, CheckpointFileKind)>,
) -> Result<(), CheckpointRefusal> {
    let mut seen = BTreeSet::new();
    for (name, kind) in files {
        if seen.len() >= CHECKPOINT_FILES_AT_MOST {
            return Err(CheckpointRefusal::TooManyFiles);
        }
        check_checkpoint_file_name(name, kind)?;
        if !seen.insert(name) {
            return Err(CheckpointRefusal::DuplicateName);
        }
    }
    Ok(())
}

/// A held file is the pinned one only when its length and its hash are both the pin's.
pub fn check_checkpoint_content(
    held_len: u64,
    held_hash: &[u8; 32],
    pinned_len: u64,
    pinned_hash: &[u8; 32],
) -> Result<(), CheckpointRefusal> {
    if held_len == pinned_len && held_hash == pinned_hash { Ok(()) } else { Err(CheckpointRefusal::ContentMismatch) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CheckpointFileKind::{Other, Weights};

    #[test]
    fn names_are_relative_plain_parts_and_weights_are_safetensors() {
        assert_eq!(check_checkpoint_file_name("1_Pooling/config.json", Other), Ok(()));
        assert_eq!(check_checkpoint_file_name("model.safetensors", Weights), Ok(()));
        for bad in ["", "/abs", "a\\b", "a/../b", "./a", "a//b", "a\u{7}", "a/"] {
            assert_eq!(check_checkpoint_file_name(bad, Other), Err(CheckpointRefusal::NameNotPlain), "{bad:?}");
        }
        assert_eq!(check_checkpoint_file_name("model.bin", Weights), Err(CheckpointRefusal::NameNotPlain));
    }

    #[test]
    fn a_name_twice_or_too_many_files_is_refused() {
        let twice = [("a.json", Other), ("a.json", Other)];
        assert_eq!(check_checkpoint_file_names(twice), Err(CheckpointRefusal::DuplicateName));
        let names: Vec<String> = (0..=CHECKPOINT_FILES_AT_MOST).map(|n| format!("f{n}")).collect();
        let many = names.iter().map(|name| (name.as_str(), Other));
        assert_eq!(check_checkpoint_file_names(many), Err(CheckpointRefusal::TooManyFiles));
    }

    #[test]
    fn only_a_file_of_the_pinned_length_and_hash_is_loaded() {
        let pin = [7_u8; 32];
        assert_eq!(check_checkpoint_content(10, &pin, 10, &pin), Ok(()));
        assert_eq!(check_checkpoint_content(9, &pin, 10, &pin), Err(CheckpointRefusal::ContentMismatch));
        assert_eq!(check_checkpoint_content(10, &[8; 32], 10, &pin), Err(CheckpointRefusal::ContentMismatch));
    }
}
