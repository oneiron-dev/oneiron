// PORTED FROM crates/oneiron/src/code_revision/tree_inventory.rs @ fc850abbb26
//! The whole tree of a commit (FIX 6868): the reviewed documents and every other path as bytes by hash with
//! its mode are a disjoint, complete partition of the tree. The tree is read from the pinned tree (the
//! spine's read), never from a live checkout; this module takes its entries and what was measured of them
//! as values and gives the partition or the reason there is none. Old lines 200 to 311.

use std::collections::{BTreeMap, BTreeSet};

use crate::code_refusal::CodeRefusal;
use crate::file_mode::{MODE_GITLINK, validate_code_file_mode};
use core_pack_api::base::fingerprint::file_hash;

/// One entry of a tree by path: its Git object id and mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub object_id: String,
    pub mode: u32,
}

/// A path that is bytes, not a document: what its bytes hash to, their size and its mode. A gitlink's
/// "bytes" are its object id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeBlob {
    pub object_id: String,
    pub content_hash: [u8; 32],
    pub size_bytes: u64,
    pub mode: u32,
}

/// The partition: each reviewed document with its path and mode, and every other path as a blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreePartition<D: Ord> {
    pub documents: BTreeMap<D, (String, u32)>,
    pub blobs: BTreeMap<String, TreeBlob>,
}

/// Why a tree and its reviewed documents make no partition: the tested tree is not what was reviewed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartitionMismatch {
    /// A reviewed document's mode is not the tree's mode at its path.
    DocumentDiffers { path: String },
    /// One document is reviewed at two paths.
    DocumentAtTwoPaths { path: String },
    /// A reviewed document's path is not in the tree.
    DocumentNotInTree { path: String },
}

/// Refuses an entry whose path has an empty, `.`, `..` or `.git` part, or whose mode a tree does not keep.
///
/// # Errors
/// [`CodeRefusal::InvalidTree`].
pub fn check_tree_entries(entries: &BTreeMap<String, TreeEntry>) -> Result<(), CodeRefusal> {
    for (path, entry) in entries {
        if path.split('/').any(|part| part.is_empty() || matches!(part, "." | ".." | ".git")) {
            return Err(CodeRefusal::InvalidTree("unsafe code tree path"));
        }
        validate_code_file_mode(entry.mode).map_err(|_| CodeRefusal::InvalidTree("unsupported code tree mode"))?;
    }
    Ok(())
}

/// The paths whose bytes must be read to judge the tree (FIX 7349), in path order: a gitlink never; a
/// reviewed document unless `verified` holds its path (a sealed parent proved it at the same object); any
/// other path unless `known` already measured its object.
///
/// # Errors
/// As [`check_tree_entries`].
pub fn paths_to_read<'a, D>(
    entries: &'a BTreeMap<String, TreeEntry>,
    documents: &BTreeMap<String, (D, u32)>,
    known: &BTreeMap<String, ([u8; 32], u64)>,
    verified: &BTreeSet<String>,
) -> Result<Vec<(&'a str, &'a str)>, CodeRefusal> {
    check_tree_entries(entries)?;
    Ok(entries
        .iter()
        .filter(|(path, entry)| {
            entry.mode != MODE_GITLINK
                && if documents.contains_key(*path) {
                    !verified.contains(*path)
                } else {
                    !known.contains_key(&entry.object_id)
                }
        })
        .map(|(path, entry)| (path.as_str(), entry.object_id.as_str()))
        .collect())
}

/// The partition of `entries` into the reviewed `documents` (by path: the document and the mode it was
/// reviewed with) and blobs. A blob's hash and size come from `measured` (by path: what the read of
/// [`paths_to_read`] gave) or else from `known` (by object id). That a document's bytes are the tree's bytes is
/// the caller's check, made while it reads.
///
/// # Errors
/// As [`check_tree_entries`]; a blob neither measured nor known (the reads disagree). `Ok(Err(_))`: the tree is
/// not what was reviewed.
pub fn partition_tree<D: Ord + Clone>(
    entries: &BTreeMap<String, TreeEntry>,
    documents: &BTreeMap<String, (D, u32)>,
    measured: &BTreeMap<String, ([u8; 32], u64)>,
    known: &BTreeMap<String, ([u8; 32], u64)>,
) -> Result<Result<TreePartition<D>, PartitionMismatch>, CodeRefusal> {
    check_tree_entries(entries)?;
    let mut partition = TreePartition { documents: BTreeMap::new(), blobs: BTreeMap::new() };
    for (path, entry) in entries {
        if let Some((document, mode)) = documents.get(path) {
            if *mode != entry.mode {
                return Ok(Err(PartitionMismatch::DocumentDiffers { path: path.clone() }));
            }
            if partition.documents.insert(document.clone(), (path.clone(), *mode)).is_some() {
                return Ok(Err(PartitionMismatch::DocumentAtTwoPaths { path: path.clone() }));
            }
            continue;
        }
        let (content_hash, size_bytes) = if entry.mode == MODE_GITLINK {
            (file_hash(entry.object_id.as_bytes()), entry.object_id.len() as u64)
        } else if let Some(read) = measured.get(path) {
            *read
        } else {
            *known.get(&entry.object_id).ok_or(CodeRefusal::InvalidTree("the tested tree reads disagree"))?
        };
        partition.blobs.insert(
            path.clone(),
            TreeBlob { object_id: entry.object_id.clone(), content_hash, size_bytes, mode: entry.mode },
        );
    }
    if let Some(path) = documents.keys().find(|path| !entries.contains_key(*path)) {
        return Ok(Err(PartitionMismatch::DocumentNotInTree { path: path.clone() }));
    }
    Ok(Ok(partition))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(oid: char, mode: u32) -> TreeEntry {
        TreeEntry { object_id: oid.to_string().repeat(40), mode }
    }
    fn tree() -> BTreeMap<String, TreeEntry> {
        BTreeMap::from([
            ("README.md".to_owned(), entry('1', 0o100_644)),
            ("run.sh".to_owned(), entry('2', 0o100_755)),
            ("src/lib.rs".to_owned(), entry('3', 0o100_644)),
            ("vendor/sub".to_owned(), entry('4', 0o160_000)),
        ])
    }

    /// FIX 6868: documents and blobs are disjoint and together are every path of the tree.
    #[test]
    fn documents_and_blobs_partition_the_whole_tree() {
        let entries = tree();
        let documents = BTreeMap::from([("src/lib.rs".to_owned(), (7u32, 0o100_644))]);
        let to_read = paths_to_read(&entries, &documents, &BTreeMap::new(), &BTreeSet::new()).unwrap();
        assert_eq!(to_read.iter().map(|(p, _)| *p).collect::<Vec<_>>(), ["README.md", "run.sh", "src/lib.rs"]);
        let measured =
            BTreeMap::from([("README.md".to_owned(), ([1; 32], 10)), ("run.sh".to_owned(), ([2; 32], 20))]);
        let partition = partition_tree(&entries, &documents, &measured, &BTreeMap::new()).unwrap().unwrap();
        assert_eq!(partition.documents, BTreeMap::from([(7, ("src/lib.rs".to_owned(), 0o100_644))]));
        let blob_paths: BTreeSet<&str> = partition.blobs.keys().map(String::as_str).collect();
        assert_eq!(blob_paths, BTreeSet::from(["README.md", "run.sh", "vendor/sub"]));
        assert_eq!(partition.blobs.len() + partition.documents.len(), entries.len());
        let link = &partition.blobs["vendor/sub"];
        assert_eq!((link.content_hash, link.size_bytes), (file_hash("4".repeat(40).as_bytes()), 40));
    }

    /// FIX 7349: what a sealed parent measured or proved is not read again.
    #[test]
    fn a_known_object_or_a_verified_document_is_not_read_again() {
        let entries = tree();
        let documents = BTreeMap::from([("src/lib.rs".to_owned(), (7u32, 0o100_644))]);
        let known = BTreeMap::from([("1".repeat(40), ([1; 32], 10))]);
        let verified = BTreeSet::from(["src/lib.rs".to_owned()]);
        let to_read = paths_to_read(&entries, &documents, &known, &verified).unwrap();
        assert_eq!(to_read.iter().map(|(p, _)| *p).collect::<Vec<_>>(), ["run.sh"]);
        let measured = BTreeMap::from([("run.sh".to_owned(), ([2; 32], 20))]);
        let partition = partition_tree(&entries, &documents, &measured, &known).unwrap().unwrap();
        assert_eq!(partition.blobs["README.md"].content_hash, [1; 32]);
        // A blob nobody measured and no parent knew: the reads disagree.
        assert!(partition_tree(&entries, &documents, &BTreeMap::new(), &known).is_err());
    }

    #[test]
    fn a_tree_that_is_not_what_was_reviewed_is_named() {
        let entries = tree();
        let measured = BTreeMap::from([
            ("README.md".to_owned(), ([1; 32], 10)),
            ("run.sh".to_owned(), ([2; 32], 20)),
            ("src/lib.rs".to_owned(), ([3; 32], 30)),
        ]);
        let wrong_mode = BTreeMap::from([("src/lib.rs".to_owned(), (7u32, 0o100_755))]);
        assert_eq!(
            partition_tree(&entries, &wrong_mode, &measured, &BTreeMap::new()).unwrap(),
            Err(PartitionMismatch::DocumentDiffers { path: "src/lib.rs".into() })
        );
        let twice = BTreeMap::from([("README.md".to_owned(), (7u32, 0o100_644)), ("src/lib.rs".to_owned(), (7, 0o100_644))]);
        assert_eq!(
            partition_tree(&entries, &twice, &measured, &BTreeMap::new()).unwrap(),
            Err(PartitionMismatch::DocumentAtTwoPaths { path: "src/lib.rs".into() })
        );
        let missing = BTreeMap::from([("gone.rs".to_owned(), (7u32, 0o100_644))]);
        assert_eq!(
            partition_tree(&entries, &missing, &measured, &BTreeMap::new()).unwrap(),
            Err(PartitionMismatch::DocumentNotInTree { path: "gone.rs".into() })
        );
    }

    #[test]
    fn an_unsafe_path_or_a_mode_a_tree_does_not_keep_is_refused() {
        for path in ["a/../b", ".git/config", "a//b", "./a", "a/.git"] {
            let entries = BTreeMap::from([(path.to_owned(), entry('1', 0o100_644))]);
            assert_eq!(check_tree_entries(&entries), Err(CodeRefusal::InvalidTree("unsafe code tree path")), "{path}");
        }
        let directory = BTreeMap::from([("a".to_owned(), entry('1', 0o040_000))]);
        assert!(check_tree_entries(&directory).is_err());
    }
}
