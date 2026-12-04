// PORTED FROM crates/oneiron/src/code_revision/integrity.rs @ fc850abbb26
//! The fold of a chain of commits, and its proof (old `integrity.rs` lines 357 to 493 and `integrity/walk.rs`):
//! every fold of a chain is computed again and compared; the walk is on an explicit stack, so a long chain
//! completes, never refused past a step count (the body's walks keep that rule: the key `code.chain.commits`
//! is 0, no ceiling, until the Owner sets one of their own); a parent belongs to the child's repository; a revert names an
//! ancestor of its parent; a cycle is refused. The fold is the core's fingerprint under the purpose
//! `code.commit.fold`, not a hasher with a domain string of the pack's own. The commits are values the
//! caller read (one moment, G37); what a commit's tree hashes to is the caller's too.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use core_pack_api::base::{Id, Purpose};

/// The fingerprint purpose of a commit's fold.
pub const COMMIT_FOLD_PURPOSE: Purpose = Purpose::new("code.commit.fold");

/// A commit adds a tree; a revert adds a commit whose tree is an older one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommitKind {
    Commit,
    Revert,
}

/// What the fold of one commit is made of, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitLink {
    pub repository: Id,
    pub kind: CommitKind,
    /// What the commit's map from paths to versions hashes to.
    pub tree_hash: [u8; 32],
    /// The receipt that names who, which run and which request.
    pub receipt: Option<Id>,
    pub parent: Option<Id>,
    pub reverted_to: Option<Id>,
}

/// Why a chain does not fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainRefusal {
    /// A commit the chain names was not handed in (or is gone).
    Missing { commit: Id },
    /// The parent chain comes back to a commit on it.
    Cycle { commit: Id },
    /// A parent of another repository than its child's.
    ParentInAnotherRepository { commit: Id },
    /// A revert whose target is not its parent or an ancestor of it.
    RevertNotAncestor { commit: Id },
    /// A stored fold that the fold computed again does not match (`code.fold_differs`).
    FoldDiffers { commit: Id },
}

/// The fold of one commit: its kind, its tree's hash, its receipt and the folds of its parent and of the
/// commit it reverts to.
pub fn commit_fold(
    kind: CommitKind,
    tree_hash: &[u8; 32],
    receipt: Option<Id>,
    parent_fold: Option<Id>,
    reverted_to_fold: Option<Id>,
) -> Id {
    let kind = [match kind {
        CommitKind::Commit => 0,
        CommitKind::Revert => 1,
    }];
    let optional = |id: Option<Id>| -> Vec<u8> {
        id.map_or_else(|| vec![0], |id| [&[1][..], &id.as_bytes()[..]].concat())
    };
    let (receipt, parent, reverted_to) = (optional(receipt), optional(parent_fold), optional(reverted_to_fold));
    Id::of(COMMIT_FOLD_PURPOSE, &[&kind, tree_hash, &receipt, &parent, &reverted_to])
}

/// One path of a commit's tree that is a document: the document, its version at the commit (the core's
/// version bytes, G37) and its mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentAtVersion {
    pub document: Id,
    pub version: Vec<u8>,
    pub mode: u32,
}

/// What a commit's tree hashes to (old `file_frontiers.rs` lines 16 to 65): its message, every document path
/// with its document, version and mode, and every other path with its bytes' hash, size and mode, in path
/// order. It takes no author: an erase of the author leaves every fold unchanged (FIX 6258).
pub fn commit_tree_hash(
    message: &str,
    documents: &std::collections::BTreeMap<String, DocumentAtVersion>,
    blobs: &std::collections::BTreeMap<String, crate::tree_partition::TreeBlob>,
) -> [u8; 32] {
    let mut parts: Vec<Vec<u8>> = vec![b"tree".to_vec(), message.as_bytes().to_vec()];
    parts.push((documents.len() as u64).to_le_bytes().to_vec());
    for (path, at) in documents {
        parts.push(path.as_bytes().to_vec());
        parts.push(at.document.as_bytes().to_vec());
        parts.push(at.version.clone());
        parts.push(at.mode.to_le_bytes().to_vec());
    }
    parts.push((blobs.len() as u64).to_le_bytes().to_vec());
    for (path, blob) in blobs {
        parts.push(path.as_bytes().to_vec());
        parts.push(blob.content_hash.to_vec());
        parts.push(blob.size_bytes.to_le_bytes().to_vec());
        parts.push(blob.mode.to_le_bytes().to_vec());
    }
    let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    *Id::of(COMMIT_FOLD_PURPOSE, &parts).as_bytes()
}

/// The fold of `head` and of every commit its parent and revert links reach, each computed again from
/// `commits` and compared with `stored` where a fold was stored. A commit reached twice is proven once.
///
/// # Errors
/// The first [`ChainRefusal`] met.
pub fn fold_chain(
    head: Id,
    commits: &HashMap<Id, CommitLink>,
    stored: &HashMap<Id, Id>,
) -> Result<HashMap<Id, Id>, ChainRefusal> {
    enum Frame {
        Enter(Id),
        Exit(Id),
    }
    let link = |commit: Id| commits.get(&commit).ok_or(ChainRefusal::Missing { commit });
    let mut proven: HashMap<Id, Id> = HashMap::new();
    let mut on_path: std::collections::HashSet<Id> = std::collections::HashSet::new();
    let mut stack = vec![Frame::Enter(head)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Enter(commit) => {
                if proven.contains_key(&commit) {
                    continue;
                }
                if !on_path.insert(commit) {
                    return Err(ChainRefusal::Cycle { commit });
                }
                let this = link(commit)?;
                if let Some(parent) = this.parent
                    && link(parent)?.repository != this.repository
                {
                    return Err(ChainRefusal::ParentInAnotherRepository { commit });
                }
                if let Some(reverted_to) = this.reverted_to {
                    link(reverted_to)?;
                }
                stack.push(Frame::Exit(commit));
                for dependency in [this.reverted_to, this.parent].into_iter().flatten() {
                    if proven.contains_key(&dependency) {
                        continue;
                    }
                    if on_path.contains(&dependency) {
                        return Err(ChainRefusal::Cycle { commit: dependency });
                    }
                    stack.push(Frame::Enter(dependency));
                }
            }
            Frame::Exit(commit) => {
                let this = link(commit)?;
                let fold_of = |id: Option<Id>| id.map(|id| proven[&id]);
                let fold = commit_fold(this.kind, &this.tree_hash, this.receipt, fold_of(this.parent), fold_of(this.reverted_to));
                if stored.get(&commit).is_some_and(|stored| *stored != fold) {
                    return Err(ChainRefusal::FoldDiffers { commit });
                }
                proven.insert(commit, fold);
                on_path.remove(&commit);
            }
        }
    }
    check_reverts_name_ancestors(&proven, commits)?;
    Ok(proven)
}

/// Every revert with a parent names that parent or an ancestor of it on the parent links. One walk of the
/// proven commits gives each an entry and an exit number; an ancestor's span holds its descendant's, so each
/// revert is one comparison and the whole check is linear in the chain.
fn check_reverts_name_ancestors(proven: &HashMap<Id, Id>, commits: &HashMap<Id, CommitLink>) -> Result<(), ChainRefusal> {
    let mut children: HashMap<Id, Vec<Id>> = HashMap::new();
    let mut roots = Vec::new();
    let mut ids: Vec<Id> = proven.keys().copied().collect();
    ids.sort_unstable();
    for &commit in &ids {
        match commits[&commit].parent {
            Some(parent) => children.entry(parent).or_default().push(commit),
            None => roots.push(commit),
        }
    }
    let mut span: HashMap<Id, (u64, u64)> = HashMap::with_capacity(ids.len());
    let mut clock = 0u64;
    for root in roots {
        let mut stack = vec![(root, false)];
        while let Some((commit, done)) = stack.pop() {
            clock += 1;
            if done {
                span.entry(commit).and_modify(|s| s.1 = clock);
                continue;
            }
            span.insert(commit, (clock, u64::MAX));
            stack.push((commit, true));
            for child in children.get(&commit).into_iter().flatten() {
                stack.push((*child, false));
            }
        }
    }
    for &commit in &ids {
        let this = &commits[&commit];
        if let (Some(parent), Some(reverted_to)) = (this.parent, this.reverted_to) {
            let (Some(p), Some(a)) = (span.get(&parent), span.get(&reverted_to)) else {
                return Err(ChainRefusal::RevertNotAncestor { commit });
            };
            if !(a.0 <= p.0 && p.1 <= a.1) {
                return Err(ChainRefusal::RevertNotAncestor { commit });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: Purpose = Purpose::new("code-history.test.commit");
    fn id(n: u64) -> Id {
        Id::of(TEST, &[&n.to_le_bytes()])
    }
    fn link(repository: u64, tree: u8, parent: Option<u64>, reverted_to: Option<u64>) -> CommitLink {
        CommitLink {
            repository: id(1_000_000 + repository),
            kind: if reverted_to.is_some() { CommitKind::Revert } else { CommitKind::Commit },
            tree_hash: [tree; 32],
            receipt: Some(id(2_000_000 + u64::from(tree))),
            parent: parent.map(id),
            reverted_to: reverted_to.map(id),
        }
    }
    fn linear(n: u64) -> HashMap<Id, CommitLink> {
        (0..n).map(|k| (id(k), link(0, (k % 251) as u8, k.checked_sub(1), None))).collect()
    }

    /// FIX 6258: the tree hash binds the message, the versions and the modes, and no author can enter it.
    #[test]
    fn the_tree_hash_binds_message_versions_and_modes() {
        use crate::tree_partition::TreeBlob;
        use std::collections::BTreeMap;
        let documents = BTreeMap::from([(
            "src/lib.rs".to_owned(),
            DocumentAtVersion { document: id(1), version: vec![1, 2], mode: 0o100_644 },
        )]);
        let blobs = BTreeMap::from([(
            "logo.png".to_owned(),
            TreeBlob { object_id: "a".repeat(40), content_hash: [5; 32], size_bytes: 9, mode: 0o100_644 },
        )]);
        let hash = commit_tree_hash("first", &documents, &blobs);
        assert_eq!(hash, commit_tree_hash("first", &documents, &blobs));
        assert_ne!(hash, commit_tree_hash("second", &documents, &blobs));
        let mut retyped = documents.clone();
        retyped.get_mut("src/lib.rs").unwrap().mode = 0o100_755;
        assert_ne!(hash, commit_tree_hash("first", &retyped, &blobs));
        let mut edited = documents.clone();
        edited.get_mut("src/lib.rs").unwrap().version = vec![1, 3];
        assert_ne!(hash, commit_tree_hash("first", &edited, &blobs));
        // A path moved from the documents to the blobs is another tree.
        assert_ne!(hash, commit_tree_hash("first", &BTreeMap::new(), &blobs));
    }

    #[test]
    fn a_fold_binds_kind_tree_receipt_and_both_links() {
        let base = commit_fold(CommitKind::Commit, &[1; 32], None, None, None);
        assert_ne!(base, commit_fold(CommitKind::Revert, &[1; 32], None, None, None));
        assert_ne!(base, commit_fold(CommitKind::Commit, &[2; 32], None, None, None));
        assert_ne!(base, commit_fold(CommitKind::Commit, &[1; 32], Some(id(1)), None, None));
        let with_parent = commit_fold(CommitKind::Commit, &[1; 32], None, Some(id(1)), None);
        assert_ne!(with_parent, commit_fold(CommitKind::Commit, &[1; 32], None, None, Some(id(1))));
    }

    /// A long chain completes: the walk keeps its own stack and refuses past no step count.
    #[test]
    fn a_long_chain_folds_and_every_fold_is_computed_again() {
        let commits = linear(50_000);
        let folds = fold_chain(id(49_999), &commits, &HashMap::new()).unwrap();
        assert_eq!(folds.len(), 50_000);
        // Folds stored as computed agree; one changed below the Gate answers `code.fold_differs`.
        let mut stored = folds.clone();
        assert_eq!(fold_chain(id(49_999), &commits, &stored).unwrap(), folds);
        stored.insert(id(17), id(99));
        assert_eq!(fold_chain(id(49_999), &commits, &stored), Err(ChainRefusal::FoldDiffers { commit: id(17) }));
        // A changed tree below the head changes every fold above it.
        let mut changed = commits.clone();
        changed.get_mut(&id(3)).unwrap().tree_hash = [250; 32];
        assert_eq!(fold_chain(id(49_999), &changed, &folds), Err(ChainRefusal::FoldDiffers { commit: id(3) }));
    }

    #[test]
    fn a_revert_names_an_ancestor_and_folds() {
        let mut commits = linear(5);
        commits.insert(id(5), link(0, 9, Some(4), Some(1)));
        let folds = fold_chain(id(5), &commits, &HashMap::new()).unwrap();
        assert_eq!(folds[&id(5)], commit_fold(CommitKind::Revert, &[9; 32], commits[&id(5)].receipt, Some(folds[&id(4)]), Some(folds[&id(1)])));
        // A revert to a commit on another branch is refused.
        commits.insert(id(6), link(0, 7, Some(0), None));
        commits.insert(id(7), link(0, 8, Some(4), Some(6)));
        assert_eq!(fold_chain(id(7), &commits, &HashMap::new()), Err(ChainRefusal::RevertNotAncestor { commit: id(7) }));
    }

    #[test]
    fn a_parent_of_another_repository_a_cycle_and_a_missing_commit_are_refused() {
        let mut commits = linear(3);
        commits.get_mut(&id(1)).unwrap().repository = id(7);
        assert_eq!(fold_chain(id(2), &commits, &HashMap::new()), Err(ChainRefusal::ParentInAnotherRepository { commit: id(2) }));
        let mut cyclic = linear(3);
        cyclic.get_mut(&id(0)).unwrap().parent = Some(id(2));
        assert!(matches!(fold_chain(id(2), &cyclic, &HashMap::new()), Err(ChainRefusal::Cycle { .. })));
        let mut missing = linear(3);
        missing.remove(&id(0));
        assert_eq!(fold_chain(id(2), &missing, &HashMap::new()), Err(ChainRefusal::Missing { commit: id(0) }));
    }
}
