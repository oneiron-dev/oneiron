// PORTED FROM crates/oneiron-store/src/write_envelope/skill_record/identity.rs @ fc850abbb26
//! The path rules of a package's file tree (the checks `canonical_skill_tree_hash` made before it hashed): every
//! hub index entry, archive and fetched tree passes them before a byte is kept. The hash itself is the core's
//! fingerprint and is not here.

use std::collections::HashSet;

/// The longest path in a package tree.
pub const TREE_PATH_MAX_BYTES: usize = 1024;

/// One path: relative, `/`-joined, at most [`TREE_PATH_MAX_BYTES`], with no empty, `.` or `..` segment and no
/// backslash, colon or NUL.
///
/// # Errors
/// The path breaks a rule.
pub fn check_tree_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty()
        || path.len() > TREE_PATH_MAX_BYTES
        || path.starts_with('/')
        || path.contains(['\\', ':', '\0'])
        || path.split('/').any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err("skill tree paths must be relative, `/`-joined, without empty/dot segments, backslashes, colons, or NULs");
    }
    Ok(())
}

/// A whole tree's paths: at least one; each by [`check_tree_path`]; no two equal when ASCII case is folded
/// (`Foo` and `foo` are one file on default Windows and macOS file systems, so hashing both could authenticate
/// another tree than the one that runs); and no path that is both a file and a folder. Linear in the bytes of the
/// paths: each prefix is looked up once in a set.
///
/// # Errors
/// The tree breaks a rule.
pub fn check_tree_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), &'static str> {
    let mut folded = HashSet::new();
    for path in paths {
        check_tree_path(path)?;
        if !folded.insert(path.to_ascii_lowercase()) {
            return Err("duplicate skill tree path");
        }
    }
    if folded.is_empty() {
        return Err("skill tree must contain at least one file");
    }
    if folded.iter().any(|path| path.match_indices('/').any(|(index, _)| folded.contains(&path[..index]))) {
        return Err("skill tree path is both a file and a directory");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_must_be_relative_and_plain() {
        for bad in ["", "/abs", "a//b", "a/./b", "../x", "a\\b", "c:x", "a\0b", "a/"] {
            assert!(check_tree_path(bad).is_err(), "{bad:?}");
        }
        assert!(check_tree_path(&"a".repeat(TREE_PATH_MAX_BYTES + 1)).is_err());
        assert!(check_tree_path("skills/x/SKILL.md").is_ok());
    }

    #[test]
    fn case_folded_duplicates_and_file_folder_clashes_are_refused() {
        assert_eq!(check_tree_paths(["SKILL.md", "skill.md"]), Err("duplicate skill tree path"));
        assert_eq!(check_tree_paths(["a", "A/b"]), Err("skill tree path is both a file and a directory"));
        assert_eq!(check_tree_paths([]), Err("skill tree must contain at least one file"));
        assert!(check_tree_paths(["SKILL.md", "ref/a.md", "ref/b.md"]).is_ok());
    }
}
