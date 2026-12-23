// COPIED FROM crates/oneiron-store/src/code_snapshot/file_mode.rs @ fc850abbb26
//! The Git file modes a code snapshot keeps (FIX 6869, G4 PR1).
//!
//! An import records each path's exact Git mode; an ordinary new file is
//! the one default below. A missing mode is never recovered from that
//! default: the snapshot codec requires it on every entry.
use crate::code_refusal::CodeRefusal;

/// The mode of a gitlink (a submodule's commit): only its OID is kept.
pub const MODE_GITLINK: u32 = 0o160_000;

/// The mode of an ordinary new file: a regular, non-executable blob.
pub const DEFAULT_CODE_FILE_MODE: u32 = 0o100_644;

/// An executable regular file.
const MODE_EXECUTABLE: u32 = 0o100_755;
/// A symbolic link, whose bytes are its target text.
const MODE_SYMLINK: u32 = 0o120_000;

/// Whether `mode` is one a code snapshot keeps: a regular file, an
/// executable, symbolic link or opaque gitlink. A gitlink keeps only its OID.
///
/// # Errors
/// Any other mode.
pub fn validate_code_file_mode(mode: u32) -> Result<(), CodeRefusal> {
    if matches!(
        mode,
        DEFAULT_CODE_FILE_MODE | MODE_EXECUTABLE | MODE_SYMLINK | MODE_GITLINK
    ) {
        return Ok(());
    }
    Err(CodeRefusal::InvalidTree(
        "file mode must be 100644, 100755, 120000 or 160000",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FIX 6869: the four Git modes a tree keeps pass, and nothing else does (a directory's 040000, a
    /// group-writable 100664, zero).
    #[test]
    fn only_the_four_git_modes_are_kept() {
        for mode in [0o100_644, 0o100_755, 0o120_000, 0o160_000] {
            assert_eq!(validate_code_file_mode(mode), Ok(()));
        }
        for mode in [0, 0o040_000, 0o100_664, 0o100_600, 0o644] {
            assert!(
                validate_code_file_mode(mode).is_err(),
                "{mode:o} must be refused"
            );
        }
    }
}
