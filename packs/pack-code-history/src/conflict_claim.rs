// PORTED FROM crates/oneiron/src/repo_mutation/conflict_value.rs @ fc850abbb26
//! The values of a conflict as a typed claim: an open conflict (the base, the two trees, the paths) and its
//! resolution, a newer claim that names the open one and the chosen tree. The old closed set of MessagePack
//! keys is the closed set of fields here; every field's rule is checked when a value is made and again when
//! stored bytes are read, and bytes past the value are refused. No count of paths refuses a conflict
//! (FIX 8831): a row's own size bounds them.

use serde::{Deserialize, Serialize};

use crate::code_refusal::CodeRefusal;
use crate::repository_path::{check_repository_path, check_text_field};
use crate::rows::VAULT_TREE_HASH_HEX_LEN;
use core_pack_api::base::Id;

/// The version of the two values below.
pub const CONFLICT_VALUE_SCHEMA_VERSION: u8 = 1;
/// The one kind of conflict: two writers of one branch.
pub const CONFLICT_KIND_REPOSITORY_BRANCH: &str = "repo_branch";
/// The longest reference to a repository, in bytes (a bound of the forms' decoders: brief 9).
pub const REPOSITORY_REFERENCE_MAX_BYTES: usize = 1024;
/// The longest branch label, in bytes.
pub const BRANCH_LABEL_MAX_BYTES: usize = 256;
/// The length of a Git object id (a tree) in hex.
pub const GIT_OBJECT_HASH_HEX_LEN: usize = 40;

/// An open conflict on a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenConflict {
    schema_version: u8,
    kind: String,
    repository: String,
    branch: String,
    base_tree: String,
    ours_tree: String,
    theirs_tree: String,
    conflicted_paths: Vec<String>,
    proposals: Vec<Id>,
}

/// The resolution of an open conflict: a newer claim; the open one stays readable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictResolution {
    schema_version: u8,
    kind: String,
    repository: String,
    branch: String,
    open_conflict: Id,
    resolved_tree: String,
    resolved_paths: Vec<String>,
}

impl OpenConflict {
    /// An open conflict. `conflicted_paths` are checked, sorted and kept once each.
    ///
    /// # Errors
    /// A repository reference or branch label that breaks its rule, a tree that is no 40-hex object id, no
    /// conflicted path or a bad one, other than zero or two proposals, two equal proposals.
    pub fn new(
        repository: impl Into<String>,
        branch: impl Into<String>,
        [base_tree, ours_tree, theirs_tree]: [String; 3],
        conflicted_paths: Vec<String>,
        proposals: Vec<Id>,
    ) -> Result<OpenConflict, CodeRefusal> {
        OpenConflict {
            schema_version: CONFLICT_VALUE_SCHEMA_VERSION,
            kind: CONFLICT_KIND_REPOSITORY_BRANCH.to_owned(),
            repository: repository.into(),
            branch: branch.into(),
            base_tree,
            ours_tree,
            theirs_tree,
            conflicted_paths: normalized_paths(conflicted_paths)?,
            proposals,
        }
        .checked()
    }

    pub fn repository(&self) -> &str {
        &self.repository
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    /// The base, ours and theirs trees.
    pub fn trees(&self) -> [&str; 3] {
        [&self.base_tree, &self.ours_tree, &self.theirs_tree]
    }
    pub fn conflicted_paths(&self) -> &[String] {
        &self.conflicted_paths
    }
    pub fn proposals(&self) -> &[Id] {
        &self.proposals
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("an open conflict always encodes")
    }

    /// The stored bytes of an open conflict, every rule checked again.
    ///
    /// # Errors
    /// Bytes that are no open conflict, bytes past it, and every rule of [`OpenConflict::new`].
    pub fn from_bytes(bytes: &[u8]) -> Result<OpenConflict, CodeRefusal> {
        let value: OpenConflict = read_whole(bytes)?;
        if normalized_paths(value.conflicted_paths.clone())? != value.conflicted_paths {
            return Err(CodeRefusal::InvalidConflict("repo conflict paths must be sorted and once each"));
        }
        value.checked()
    }

    fn checked(self) -> Result<OpenConflict, CodeRefusal> {
        check_head(self.schema_version, &self.kind, &self.repository, &self.branch)?;
        for tree in [&self.base_tree, &self.ours_tree, &self.theirs_tree] {
            check_git_object_hash(tree)?;
        }
        if self.conflicted_paths.is_empty() {
            return Err(CodeRefusal::InvalidConflict("repo conflict claim requires at least one conflicted path"));
        }
        match self.proposals.as_slice() {
            [] => {}
            [first, second] if first == second => {
                return Err(CodeRefusal::InvalidConflict("conflict proposals must differ"));
            }
            [_, _] => {}
            _ => return Err(CodeRefusal::InvalidConflict("conflict requires zero or two proposal refs")),
        }
        Ok(self)
    }
}

impl ConflictResolution {
    /// The resolution of the open conflict `open_conflict` by `resolved_tree`.
    ///
    /// # Errors
    /// The rules of [`OpenConflict::new`] for the repository, branch, tree and paths; no resolved path.
    pub fn new(
        repository: impl Into<String>,
        branch: impl Into<String>,
        open_conflict: Id,
        resolved_tree: impl Into<String>,
        resolved_paths: Vec<String>,
    ) -> Result<ConflictResolution, CodeRefusal> {
        ConflictResolution {
            schema_version: CONFLICT_VALUE_SCHEMA_VERSION,
            kind: CONFLICT_KIND_REPOSITORY_BRANCH.to_owned(),
            repository: repository.into(),
            branch: branch.into(),
            open_conflict,
            resolved_tree: resolved_tree.into(),
            resolved_paths: normalized_paths(resolved_paths)?,
        }
        .checked()
    }

    pub fn repository(&self) -> &str {
        &self.repository
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn open_conflict(&self) -> Id {
        self.open_conflict
    }
    pub fn resolved_tree(&self) -> &str {
        &self.resolved_tree
    }
    pub fn resolved_paths(&self) -> &[String] {
        &self.resolved_paths
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("a conflict resolution always encodes")
    }

    /// The stored bytes of a resolution, every rule checked again.
    ///
    /// # Errors
    /// Bytes that are no resolution, bytes past it, and every rule of [`ConflictResolution::new`].
    pub fn from_bytes(bytes: &[u8]) -> Result<ConflictResolution, CodeRefusal> {
        let value: ConflictResolution = read_whole(bytes)?;
        if normalized_paths(value.resolved_paths.clone())? != value.resolved_paths {
            return Err(CodeRefusal::InvalidConflict("repo conflict paths must be sorted and once each"));
        }
        value.checked()
    }

    fn checked(self) -> Result<ConflictResolution, CodeRefusal> {
        check_head(self.schema_version, &self.kind, &self.repository, &self.branch)?;
        check_git_object_hash(&self.resolved_tree)?;
        if self.resolved_paths.is_empty() {
            return Err(CodeRefusal::InvalidConflict(
                "repo conflict resolution requires at least one resolved path",
            ));
        }
        Ok(self)
    }
}

/// Every path checked, sorted and once each.
fn normalized_paths(paths: Vec<String>) -> Result<Vec<String>, CodeRefusal> {
    let mut paths = paths;
    for path in &paths {
        check_repository_path(path).map_err(|_| CodeRefusal::InvalidConflict("repo conflict path is invalid"))?;
        if path.split('/').any(|part| part == ".git") {
            return Err(CodeRefusal::InvalidConflict("repo conflict path is invalid"));
        }
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

fn read_whole<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, CodeRefusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        Ok(_) => Err(CodeRefusal::InvalidConflict("repo conflict claim value has bytes past its end")),
        Err(_) => Err(CodeRefusal::InvalidConflict("repo conflict claim value must match the pinned schema")),
    }
}

fn check_head(schema_version: u8, kind: &str, repository: &str, branch: &str) -> Result<(), CodeRefusal> {
    if schema_version != CONFLICT_VALUE_SCHEMA_VERSION {
        return Err(CodeRefusal::InvalidConflict("unsupported repo conflict claim schema_version"));
    }
    if kind != CONFLICT_KIND_REPOSITORY_BRANCH {
        return Err(CodeRefusal::InvalidConflict("repo conflict kind must be repo_branch"));
    }
    check_text_field(repository, REPOSITORY_REFERENCE_MAX_BYTES, "repo conflict repo_ref")
        .map_err(|_| CodeRefusal::InvalidConflict("repo conflict repo_ref is invalid"))?;
    check_branch_label(branch)
}

/// A branch label a ref may have: non-empty, at most [`BRANCH_LABEL_MAX_BYTES`], no NUL, no leading `-`, no
/// leading or trailing `/`, no `//`, `..` or `@{`, no control byte, no part that is empty, `.` or ends `.lock`.
pub fn check_branch_label(label: &str) -> Result<(), CodeRefusal> {
    let refused = CodeRefusal::InvalidConflict("git ref label must be a safe branch/ref label");
    if label.is_empty() || label.len() > BRANCH_LABEL_MAX_BYTES || label.contains('\0') || label.starts_with('-') {
        return Err(CodeRefusal::InvalidConflict(
            "worktree base ref must be non-empty, bounded, contain no NUL, and not start with '-'",
        ));
    }
    if label.starts_with('/')
        || label.ends_with('/')
        || label.contains("//")
        || label.contains("..")
        || label.contains("@{")
        || label.ends_with(".lock")
        || label.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(refused);
    }
    if label.split('/').any(|part| part.is_empty() || part == "." || part.ends_with(".lock")) {
        return Err(refused);
    }
    Ok(())
}

/// A tree by its hash: a Git object id (40 hex characters, either case, as the old rule read it) or a vault
/// tree's hash (32 bytes: 64 hex characters, in LOWER case only, as a locator reads it: one vault tree stands in
/// claims under one spelling), each by its exact length. Anything else is refused.
fn check_git_object_hash(hash: &str) -> Result<(), CodeRefusal> {
    let gits = hash.len() == GIT_OBJECT_HASH_HEX_LEN && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !gits && !core_pack_api::base::hex::is_lower_hex(hash, Some(VAULT_TREE_HASH_HEX_LEN)) {
        return Err(CodeRefusal::InvalidConflict("repo conflict tree hash must be a 40-hex object id or a vault tree's 64 lowercase hex characters"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const PROPOSAL: Purpose = Purpose::new("code-history.test.proposal");
    fn tree(c: char) -> String {
        c.to_string().repeat(40)
    }
    fn trees() -> [String; 3] {
        [tree('a'), tree('b'), tree('c')]
    }
    fn id(n: u8) -> Id {
        Id::of(PROPOSAL, &[&[n]])
    }

    /// The lead's ruling on L3: a tree is named by Git's 40-hex id or by a vault tree's hash (64 hex), each by
    /// its exact length; any other length is refused as before. A vault tree's hash has ONE spelling, in lower
    /// case, here as in a locator.
    #[test]
    fn a_conflict_names_a_tree_by_gits_40_hex_id_or_by_a_vault_trees_64_lowercase_hex_hash_and_by_no_other_length_or_spelling() {
        let spelt = |tree: String| (OpenConflict::new("repo-one", "main", [tree.clone(), super::tests::tree('b'), super::tests::tree('c')], vec!["a.rs".into()], Vec::new()).is_ok(), crate::code_locator::CodeLocator::new(tree, "a.rs", [0; 32], 0, 1).is_ok());
        assert_eq!(spelt("ab".repeat(32)), (true, true), "a vault tree's hash in lower case names a tree in a conflict and in a locator");
        assert_eq!(spelt("AB".repeat(32)), (false, false), "and in upper case in neither: one tree, one spelling");
        assert_eq!(spelt("aB".repeat(32)), (false, false));
        let with = |tree: String| OpenConflict::new("repo-one", "main", [tree, super::tests::tree('b'), super::tests::tree('c')], vec!["a.rs".into()], Vec::new());
        let vault_tree = with("ab".repeat(32)).expect("a vault tree's hash is a tree");
        assert_eq!(OpenConflict::from_bytes(&vault_tree.to_bytes()).unwrap(), vault_tree);
        assert!(with("A".repeat(40)).is_ok(), "the old rule stays for the Git form: either case");
        for other in [39, 41, 63, 65, 0] {
            assert!(with("a".repeat(other)).is_err(), "{other} characters name no tree");
        }
        assert!(with("g".repeat(64)).is_err(), "64 characters that are no hex name no tree");
        assert!(ConflictResolution::new("repo-one", "main", id(1), "cd".repeat(32), vec!["a.rs".into()]).is_ok());
    }

    #[test]
    fn an_open_conflict_keeps_its_paths_sorted_once_and_round_trips() {
        let open = OpenConflict::new(
            "repo-one",
            "main",
            trees(),
            vec!["b.rs".into(), "a.rs".into(), "b.rs".into()],
            vec![id(1), id(2)],
        )
        .unwrap();
        assert_eq!(open.conflicted_paths(), ["a.rs", "b.rs"]);
        assert_eq!(OpenConflict::from_bytes(&open.to_bytes()).unwrap(), open);
        let mut longer = open.to_bytes();
        longer.push(0);
        assert!(OpenConflict::from_bytes(&longer).is_err(), "bytes past the value are refused");
        assert!(OpenConflict::from_bytes(&[1, 2, 3]).is_err());
    }

    /// FIX 8831: no count of paths refuses a conflict.
    #[test]
    fn many_conflicted_paths_are_not_refused() {
        let paths: Vec<String> = (0..20_000).map(|n| format!("dir/f{n}.rs")).collect();
        let open = OpenConflict::new("r", "main", trees(), paths, vec![]).unwrap();
        assert_eq!(open.conflicted_paths().len(), 20_000);
    }

    #[test]
    fn every_rule_of_an_open_conflict_refuses() {
        let new = |branch: &str, trees: [String; 3], paths: Vec<String>, proposals: Vec<Id>| {
            OpenConflict::new("r", branch, trees, paths, proposals)
        };
        let paths = || vec!["a.rs".to_owned()];
        assert!(new("main", trees(), paths(), vec![]).is_ok());
        assert!(new("main", trees(), vec![], vec![]).is_err(), "no conflicted path");
        assert!(new("main", trees(), vec!["../a".into()], vec![]).is_err());
        assert!(new("main", trees(), vec![".git/config".into()], vec![]).is_err());
        assert!(new("main", [tree('a'), tree('b'), "abc".into()], paths(), vec![]).is_err());
        assert!(new("main", [tree('A'), tree('b'), tree('c')], paths(), vec![]).is_ok(), "either case");
        assert!(new("main", trees(), paths(), vec![id(1)]).is_err(), "one proposal");
        assert!(new("main", trees(), paths(), vec![id(1), id(1)]).is_err(), "equal proposals");
        assert!(new("main", trees(), paths(), vec![id(1), id(2), id(3)]).is_err());
        assert!(OpenConflict::new("", "main", trees(), paths(), vec![]).is_err());
    }

    #[test]
    fn a_branch_label_follows_the_safe_ref_rules() {
        for good in ["main", "feature/x", "release-1.2", "a.b/c"] {
            assert_eq!(check_branch_label(good), Ok(()), "{good}");
        }
        let long = "b".repeat(BRANCH_LABEL_MAX_BYTES + 1);
        for bad in [
            "", "-x", "/x", "x/", "a//b", "a..b", "a@{1}", "x.lock", "a.lock/b", "a/./b", "a\u{1}b", "a\0b",
            long.as_str(),
        ] {
            assert!(check_branch_label(bad).is_err(), "{bad:?} must be refused");
        }
    }

    /// A resolution is a newer claim that names the open one; the open one is not changed by it.
    #[test]
    fn a_resolution_names_its_open_conflict_and_round_trips() {
        let open_id = id(9);
        let resolution =
            ConflictResolution::new("r", "main", open_id, tree('d'), vec!["b".into(), "a".into()]).unwrap();
        assert_eq!(resolution.open_conflict(), open_id);
        assert_eq!(resolution.resolved_paths(), ["a", "b"]);
        assert_eq!(ConflictResolution::from_bytes(&resolution.to_bytes()).unwrap(), resolution);
        assert!(ConflictResolution::new("r", "main", open_id, tree('d'), vec![]).is_err());
        assert!(ConflictResolution::new("r", "main", open_id, "short", vec!["a".into()]).is_err());
        // An open conflict's bytes are no resolution.
        let open = OpenConflict::new("r", "main", trees(), vec!["a".into()], vec![]).unwrap();
        assert!(ConflictResolution::from_bytes(&open.to_bytes()).is_err());
    }

    #[test]
    fn stored_bytes_with_unsorted_paths_or_another_version_are_refused() {
        let mut open = OpenConflict::new("r", "main", trees(), vec!["a".into(), "b".into()], vec![]).unwrap();
        open.conflicted_paths.reverse();
        assert!(OpenConflict::from_bytes(&open.to_bytes()).is_err());
        open.conflicted_paths.reverse();
        open.schema_version = 2;
        assert!(OpenConflict::from_bytes(&open.to_bytes()).is_err());
        open.schema_version = 1;
        open.kind = "other".into();
        assert!(OpenConflict::from_bytes(&open.to_bytes()).is_err());
    }
}
