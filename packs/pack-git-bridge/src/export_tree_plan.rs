// PORTED FROM crates/oneiron/src/origin/export.rs @ fc850abbb26
//! A commit written as git objects, its pure half: the plan of the trees a set of files makes (deepest first, the
//! root last, each tree's entries in order), the opaque author strings, and the parents a commit takes from the
//! vault's own ancestry (`crates/oneiron/src/origin/export_parent.rs`, GIT-I8, FIX 5020). Writing the objects is
//! the organ's; reading the chain of revisions is `code.read`'s.

use std::collections::BTreeMap;

/// The bytes one export may carry in all.
pub const EXPORT_BYTES_MAX: usize = 128 * 1024 * 1024;
/// The modes a file may have: a file, an executable, a symbolic link.
pub const EXPORT_FILE_MODES: [u32; 3] = [0o100644, 0o100755, 0o120000];
/// The mode of a tree entry.
pub const TREE_MODE: u32 = 0o040000;
/// Ceiling of one path's bytes (a manifest path's bound).
pub const EXPORT_PATH_MAX_BYTES: usize = 4096;
/// Ceiling of the revisions walked for a commit's parents.
pub const ANCESTOR_DEPTH_MAX: usize = 10_000;

/// Why an export was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRefusal(pub &'static str);

/// What one file entry points at: the file of that path, or a tree planned earlier (its index in the plan).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedTarget {
    File(String),
    Tree(usize),
}

/// One entry of a planned tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedEntry {
    pub mode: u32,
    pub name: String,
    pub target: PlannedTarget,
}

/// One tree to write: its directory (`""` is the root) and its entries in name order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTree {
    pub path: String,
    pub entries: Vec<PlannedEntry>,
}

/// The trees `files` (path to mode and byte length) make, to be written in order: every tree comes after the trees
/// it holds, and the root is last. Every file and directory is written however many there are; a part that is
/// empty, `.`, `..` or `.git`, a mode outside `EXPORT_FILE_MODES`, more than `EXPORT_BYTES_MAX` bytes in all and a
/// path that is both a file and a directory are refused.
pub fn plan_export_tree(files: &BTreeMap<String, (u32, usize)>) -> Result<Vec<PlannedTree>, ExportRefusal> {
    let mut directories: BTreeMap<String, Vec<PlannedEntry>> = BTreeMap::new();
    directories.insert(String::new(), Vec::new());
    let mut total = 0usize;
    for (path, &(mode, len)) in files {
        if path.len() > EXPORT_PATH_MAX_BYTES {
            return Err(ExportRefusal("exported path passes EXPORT_PATH_MAX_BYTES"));
        }
        let parts: Vec<&str> = path.split('/').collect();
        if parts.iter().any(|part| part.is_empty() || matches!(*part, "." | ".." | ".git") || part.contains('\0')) {
            return Err(ExportRefusal("unsafe exported file path"));
        }
        total = total.checked_add(len).ok_or(ExportRefusal("export bytes overflow"))?;
        if total > EXPORT_BYTES_MAX || !EXPORT_FILE_MODES.contains(&mode) {
            return Err(ExportRefusal("export file bounds or mode"));
        }
        let mut end = 0;
        for part in &parts[..parts.len() - 1] {
            end += part.len();
            directories.entry(path[..end].to_owned()).or_default();
            end += 1;
        }
        let parent = path[..end.saturating_sub(1)].to_owned();
        let name = parts[parts.len() - 1].to_owned();
        directories
            .get_mut(&parent)
            .ok_or(ExportRefusal("export parent missing"))?
            .push(PlannedEntry { mode, name, target: PlannedTarget::File(path.clone()) });
    }
    let mut order: Vec<String> = directories.keys().filter(|path| !path.is_empty()).cloned().collect();
    order.sort_by_key(|path| std::cmp::Reverse(path.split('/').count()));
    order.push(String::new());
    let mut plan = Vec::with_capacity(order.len());
    for path in order {
        let mut entries = directories.remove(&path).ok_or(ExportRefusal("export directory missing"))?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        if entries.windows(2).any(|pair| pair[0].name == pair[1].name) {
            return Err(ExportRefusal("export path is both file and directory"));
        }
        let index = plan.len();
        if !path.is_empty() {
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
            directories
                .get_mut(parent)
                .ok_or(ExportRefusal("export tree parent missing"))?
                .push(PlannedEntry { mode: TREE_MODE, name: name.to_owned(), target: PlannedTarget::Tree(index) });
        }
        plan.push(PlannedTree { path, entries });
    }
    Ok(plan)
}

/// The public author and committer strings for an actor's pseudonym (made by the core's hash from the vault and
/// the actor only, never from a repository, path or large file): `actor-<p>` and `<p>@actor.invalid`. Linkable
/// within a vault by design; the typed actor stays the real one (FIX 5020).
#[must_use]
pub fn opaque_git_author(pseudonym_hex: &str) -> (String, String) {
    (format!("actor-{pseudonym_hex}"), format!("{pseudonym_hex}@actor.invalid"))
}

/// The `parent` headers of one raw commit object, in order (the header ends at the first empty line).
pub fn commit_parents(raw: &[u8]) -> Result<Vec<String>, ExportRefusal> {
    let mut parents = Vec::new();
    for line in raw.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            break;
        }
        if let Some(oid) = line.strip_prefix(b"parent ") {
            let oid = std::str::from_utf8(oid).map_err(|_| ExportRefusal("a commit parent is not hex"))?;
            let oid = crate::push_ref_requests::parse_git_oid(oid).map_err(|_| ExportRefusal("a commit parent is not hex"))?;
            parents.push(oid);
        }
    }
    Ok(parents)
}

/// One received push of a revision: its new commit, and whether it came from a masked copy (a copy commit, never a
/// parent, FIX 7608).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedPush {
    pub new_commit: String,
    pub from_masked_copy: bool,
}

/// The tip of the last ordinary push a revision's seal consumed completely, if any.
#[must_use]
pub fn push_boundary(received: &[ReceivedPush]) -> Option<&str> {
    received.iter().rev().find(|push| !push.from_masked_copy).map(|push| push.new_commit.as_str())
}

/// One ancestor of the revision, nearest first: the commit it was exported as, and its push boundary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AncestorExport {
    pub exported: Option<String>,
    pub push_boundary: Option<String>,
}

/// The parents an import-bound revision may take: `nearest`, the first exported ancestor or push boundary (the
/// revision's own boundary first), and `allowed`, the admitted `source` commit and every boundary of the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportParentCandidates {
    pub nearest: Option<String>,
    pub allowed: Vec<String>,
}

/// Walks `ancestors` (nearest first, the whole chain) for the candidates; a chain past `ANCESTOR_DEPTH_MAX`
/// is refused.
pub fn import_parent_candidates(
    source: &str,
    own_boundary: Option<&str>,
    ancestors: &[AncestorExport],
) -> Result<ImportParentCandidates, ExportRefusal> {
    if ancestors.len() >= ANCESTOR_DEPTH_MAX {
        return Err(ExportRefusal("tested queue revision chain passes ANCESTOR_DEPTH_MAX"));
    }
    let mut nearest = own_boundary.map(str::to_owned);
    let mut allowed = vec![source.to_owned()];
    allowed.extend(nearest.clone());
    for ancestor in ancestors {
        for boundary in [&ancestor.exported, &ancestor.push_boundary].into_iter().flatten() {
            nearest.get_or_insert_with(|| boundary.clone());
            allowed.push(boundary.clone());
        }
    }
    Ok(ImportParentCandidates { nearest, allowed })
}

/// The parents of an import-bound revision. Mapped already: its stored commit's own parents, each one the chain
/// allows (a repeat never chooses again). Not mapped: the nearest candidate, which must descend from `source`
/// (`nearest_descends` is the organ's merge-base answer), or `source` itself.
pub fn import_projection_parents(
    source: &str,
    candidates: ImportParentCandidates,
    mapped_parents: Option<Vec<String>>,
    nearest_descends: bool,
) -> Result<Vec<String>, ExportRefusal> {
    if let Some(parents) = mapped_parents {
        if parents.is_empty() || parents.iter().any(|parent| !candidates.allowed.contains(parent)) {
            return Err(ExportRefusal("a mapped projection's parent is not one its import chain allows"));
        }
        return Ok(parents);
    }
    let parent = candidates.nearest.unwrap_or_else(|| source.to_owned());
    if parent != source && !nearest_descends {
        return Err(ExportRefusal("an exported engine ancestor does not descend from the admitted commit"));
    }
    Ok(vec![parent])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> BTreeMap<String, (u32, usize)> {
        paths.iter().map(|path| ((*path).to_owned(), (0o100644, 3))).collect()
    }

    #[test]
    fn trees_come_deepest_first_with_the_root_last_and_entries_in_order() {
        let plan = plan_export_tree(&files(&["b.txt", "a/x/y.txt", "a/z.txt"])).unwrap();
        let paths: Vec<&str> = plan.iter().map(|tree| tree.path.as_str()).collect();
        assert_eq!(paths, ["a/x", "a", ""]);
        let root = &plan[2];
        assert_eq!(root.entries[0], PlannedEntry { mode: TREE_MODE, name: "a".into(), target: PlannedTarget::Tree(1) });
        assert_eq!(root.entries[1].target, PlannedTarget::File("b.txt".into()));
        assert_eq!(plan[1].entries.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>(), ["x", "z.txt"]);
    }

    #[test]
    fn unsafe_parts_bad_modes_too_many_bytes_and_a_file_that_is_a_directory_are_refused() {
        for bad in ["a//b", "./a", "a/../b", ".git/config", "a/"] {
            assert_eq!(plan_export_tree(&files(&[bad])), Err(ExportRefusal("unsafe exported file path")), "{bad}");
        }
        let mut odd = files(&["a"]);
        odd.insert("b".into(), (0o100600, 1));
        assert!(plan_export_tree(&odd).is_err());
        let mut big = files(&["a"]);
        big.insert("b".into(), (0o100644, EXPORT_BYTES_MAX));
        assert!(plan_export_tree(&big).is_err());
        assert_eq!(plan_export_tree(&files(&["a", "a/b"])), Err(ExportRefusal("export path is both file and directory")));
    }

    #[test]
    fn parents_are_read_from_the_commit_header_only() {
        let a = "a".repeat(40);
        let raw = format!("tree {}\nparent {a}\nauthor x\n\nparent {}\n", "1".repeat(40), "b".repeat(40));
        assert_eq!(commit_parents(raw.as_bytes()).unwrap(), vec![a]);
        assert!(commit_parents(b"parent zz\n").is_err());
    }

    #[test]
    fn an_import_takes_its_nearest_boundary_and_a_mapped_one_keeps_its_parents() {
        let source = "1".repeat(40);
        let exported = "2".repeat(40);
        let masked = ReceivedPush { new_commit: "9".repeat(40), from_masked_copy: true };
        assert_eq!(push_boundary(&[masked]), None, "a masked copy's commit is never a parent");
        let ancestors = [AncestorExport::default(), AncestorExport { exported: Some(exported.clone()), push_boundary: None }];
        let candidates = import_parent_candidates(&source, None, &ancestors).unwrap();
        assert_eq!(candidates.nearest.as_deref(), Some(exported.as_str()));
        assert_eq!(import_projection_parents(&source, candidates.clone(), None, true).unwrap(), vec![exported.clone()]);
        assert!(import_projection_parents(&source, candidates.clone(), None, false).is_err());
        assert!(import_projection_parents(&source, candidates.clone(), Some(vec!["3".repeat(40)]), true).is_err());
        assert_eq!(import_projection_parents(&source, candidates, Some(vec![source.clone()]), false).unwrap(), vec![source.clone()]);
        let alone = import_parent_candidates(&source, None, &[]).unwrap();
        assert_eq!(import_projection_parents(&source, alone, None, false).unwrap(), vec![source]);
    }
}
