// PORTED FROM crates/oneiron-store/src/write_envelope/skill_record/identity.rs @ fc850abbb26
//! The path rules of a package's file tree (the checks `canonical_skill_tree_hash` made before it hashed): every
//! hub index entry, archive and fetched tree passes them before a byte is kept. This module's
//! [`tree_hash`] computes the legacy SHA-256 package hash locally.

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

/// The domain tag of a package's content hash, as the old tree hash wrote it first.
const TREE_HASH_DOMAIN: &[u8] = b"oneiron.skill.tree.v1\0";

/// The content hash of a package, as the old tree hash made it (`canonical_skill_tree_hash`): SHA-256 over the
/// domain tag, the count of files, then each path and content behind its length (eight bytes, big end first), in
/// the order of the paths' bytes. The order the files arrive in never matters. Lowercase hex.
///
/// # Errors
/// The tree breaks a rule of [`check_tree_paths`].
pub fn tree_hash<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Result<String, &'static str> {
    let mut entries: Vec<_> = files.into_iter().collect();
    canonical_tree_hash(&mut entries, |&(path, content)| (path, content))
}

// Validate in transport order, then keep the files in exactly the order that was hashed.
pub(crate) fn canonical_tree_hash<T>(
    entries: &mut [T],
    parts: impl Fn(&T) -> (&str, &[u8]),
) -> Result<String, &'static str> {
    use sha2::{Digest, Sha256};
    check_tree_paths(entries.iter().map(|entry| parts(entry).0))?;
    entries.sort_unstable_by(|a, b| parts(a).0.cmp(parts(b).0));
    let mut digest = Sha256::new();
    digest.update(TREE_HASH_DOMAIN);
    digest.update((entries.len() as u64).to_be_bytes());
    for entry in entries {
        let (path, content) = parts(entry);
        digest.update((path.len() as u64).to_be_bytes());
        digest.update(path.as_bytes());
        digest.update((content.len() as u64).to_be_bytes());
        digest.update(content);
    }
    Ok(core_pack_api::base::hex::encode(&digest.finalize()))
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

    /// The old repository's kept vectors (`fingerprint_keep_skill_tree.rs`): a hash pinned before the move is the
    /// hash after it, whatever order the files arrive in.
    #[test]
    fn the_tree_hash_keeps_the_old_vectors_in_any_order() {
        let skill: (&str, &[u8]) = ("SKILL.md", b"# demo skill\n");
        let script: (&str, &[u8]) = ("scripts/run.sh", b"echo hi\n");
        assert_eq!(tree_hash([skill]).unwrap(), "7e070ad60eac3f513daa2777987ec08ddcc2c8a9eaf3e42e204729c787a9cfb3");
        assert_eq!(tree_hash([skill, script]).unwrap(), "c4f2fad6eeab4789a4560a3ee555ad9be4384b57c55f3a72b9244351a7508460");
        assert_eq!(tree_hash([script, skill]).unwrap(), tree_hash([skill, script]).unwrap());
        assert!(tree_hash([skill, ("skill.md", b"x".as_slice())]).is_err());
        assert!(tree_hash(std::iter::empty()).is_err());
    }
}
