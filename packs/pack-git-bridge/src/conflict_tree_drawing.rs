// PORTED FROM crates/oneiron/src/origin/conflict_tree.rs @ fc850abbb26
//! A conflict drawn as a git tree, for export only: the typed claim of `code-history` stays the truth. The files of
//! the three sides are read by the organ and handed in; the drawing is ours with each conflicted path replaced by a
//! marker file and every side kept as plain blobs under `.jjconflict/`, with a manifest.

use std::collections::BTreeMap;
use std::ops::Bound;

use serde::Serialize;

/// The drawing's encoding, named in the marker files and the manifest.
pub const CONFLICT_TREE_ENCODING: &str = "oneiron.conflict-tree.v1";
const NAMESPACE: &str = ".jjconflict";

/// One file of a tree: its mode and bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    pub mode: u32,
    pub content: Vec<u8>,
}

/// The claim being drawn: its id in hex, the three trees and the conflicted paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictClaim {
    pub claim_hex: String,
    pub base_tree: String,
    pub ours_tree: String,
    pub theirs_tree: String,
    pub conflicted_paths: Vec<String>,
}

/// Why a drawing was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictDrawingRefusal(pub &'static str);

#[derive(Serialize)]
struct SideEntry<'a> {
    path: &'a str,
    mode: u32,
    storage: String,
}

#[derive(Serialize)]
struct Sides<'a> {
    base: Vec<SideEntry<'a>>,
    ours: Vec<SideEntry<'a>>,
    theirs: Vec<SideEntry<'a>>,
}

#[derive(Serialize)]
struct Descriptor<'a> {
    path: &'a str,
    sides: Sides<'a>,
}

#[derive(Serialize)]
struct Manifest<'a> {
    encoding: &'a str,
    claim_id: &'a str,
    base_tree: &'a str,
    ours_tree: &'a str,
    theirs_tree: &'a str,
    conflicts: Vec<Descriptor<'a>>,
}

/// The files at `path` and under `path/`, by a range of the map: no scan of the rest.
fn at_or_under<'a>(
    files: &'a BTreeMap<String, TreeFile>,
    path: &'a str,
) -> impl Iterator<Item = (&'a String, &'a TreeFile)> + 'a {
    let exact = files.get_key_value(path);
    let start = format!("{path}/");
    let end = format!("{path}0");
    exact.into_iter().chain(files.range::<String, _>((Bound::Included(start), Bound::Excluded(end))))
}

/// The tree drawn for `claim`: ours, with each conflicted path (and what was under it, and a file standing where
/// one of its parents is) replaced by a marker, every side's file at or under it kept as a plain blob at
/// `.jjconflict/<hex of the path>/<side>/file` or `.../tree/<rest>` (a symbolic link too: never a live link), and
/// `.jjconflict/manifest.json`. A side that already holds `.jjconflict` is refused.
pub fn draw_conflict_tree(
    claim: &ConflictClaim,
    base: &BTreeMap<String, TreeFile>,
    ours: &BTreeMap<String, TreeFile>,
    theirs: &BTreeMap<String, TreeFile>,
) -> Result<BTreeMap<String, TreeFile>, ConflictDrawingRefusal> {
    if [base, ours, theirs].iter().any(|files| at_or_under(files, NAMESPACE).next().is_some()) {
        return Err(ConflictDrawingRefusal("conflict encoding namespace is already occupied"));
    }
    let mut out = ours.clone();
    let mut conflicts = Vec::with_capacity(claim.conflicted_paths.len());
    for path in &claim.conflicted_paths {
        let encoded: String = path.bytes().map(|byte| format!("{byte:02x}")).collect();
        let prefix = format!("{NAMESPACE}/{encoded}");
        let mut side_entries = [Vec::new(), Vec::new(), Vec::new()];
        for ((name, files), entries) in [("base", base), ("ours", ours), ("theirs", theirs)].into_iter().zip(&mut side_entries) {
            for (source, file) in at_or_under(files, path) {
                let storage =
                    if source == path { "file".to_owned() } else { format!("tree/{}", &source[path.len() + 1..]) };
                out.insert(format!("{prefix}/{name}/{storage}"), TreeFile { mode: 0o100644, content: file.content.clone() });
                entries.push(SideEntry { path: source, mode: file.mode, storage });
            }
        }
        let under: Vec<String> = at_or_under(&out, path).map(|(key, _)| key.clone()).collect();
        for key in under {
            out.remove(&key);
        }
        for (at, _) in path.match_indices('/') {
            out.remove(&path[..at]);
        }
        let marker = format!("<<<<<<< UNRESOLVED {CONFLICT_TREE_ENCODING}\nclaim={}\nsides={prefix}\n>>>>>>>\n", claim.claim_hex);
        out.insert(path.clone(), TreeFile { mode: 0o100644, content: marker.into_bytes() });
        let [base_entries, ours_entries, theirs_entries] = side_entries;
        conflicts.push(Descriptor { path, sides: Sides { base: base_entries, ours: ours_entries, theirs: theirs_entries } });
    }
    let manifest = Manifest {
        encoding: CONFLICT_TREE_ENCODING,
        claim_id: &claim.claim_hex,
        base_tree: &claim.base_tree,
        ours_tree: &claim.ours_tree,
        theirs_tree: &claim.theirs_tree,
        conflicts,
    };
    let content = serde_json::to_vec(&manifest).map_err(|_| ConflictDrawingRefusal("conflict manifest encode"))?;
    out.insert(format!("{NAMESPACE}/manifest.json"), TreeFile { mode: 0o100644, content });
    Ok(out)
}

/// The message of the drawn commit; its moment is the claim's, not the clock's, so a repeat draws the same commit.
#[must_use]
pub fn conflict_commit_message(claim_hex: &str) -> String {
    format!("Conflict {claim_hex}\n\nOneiron-Claim: {claim_hex}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(entries: &[(&str, &str)]) -> BTreeMap<String, TreeFile> {
        entries
            .iter()
            .map(|(path, text)| ((*path).to_owned(), TreeFile { mode: 0o100644, content: text.as_bytes().to_vec() }))
            .collect()
    }

    fn claim(paths: &[&str]) -> ConflictClaim {
        ConflictClaim {
            claim_hex: "c1".into(),
            base_tree: "b".into(),
            ours_tree: "o".into(),
            theirs_tree: "t".into(),
            conflicted_paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        }
    }

    #[test]
    fn a_conflicted_path_becomes_a_marker_and_every_side_is_kept_as_blobs() {
        let base = tree(&[("src/a.rs", "base")]);
        let ours = tree(&[("src/a.rs", "ours"), ("src/ab.rs", "keep"), ("README", "r")]);
        let theirs = tree(&[("src/a.rs/inner", "theirs")]);
        let out = draw_conflict_tree(&claim(&["src/a.rs"]), &base, &ours, &theirs).unwrap();
        let prefix = ".jjconflict/7372632f612e7273";
        assert!(String::from_utf8_lossy(&out["src/a.rs"].content).starts_with("<<<<<<< UNRESOLVED oneiron.conflict-tree.v1"));
        assert_eq!(out[&format!("{prefix}/base/file")].content, b"base");
        assert_eq!(out[&format!("{prefix}/ours/file")].content, b"ours");
        assert_eq!(out[&format!("{prefix}/theirs/tree/inner")].content, b"theirs");
        assert_eq!(out["src/ab.rs"].content, b"keep", "a sibling that shares a prefix stays");
        let manifest: serde_json::Value = serde_json::from_slice(&out[".jjconflict/manifest.json"].content).unwrap();
        assert_eq!(manifest["conflicts"][0]["sides"]["theirs"][0]["storage"], "tree/inner");
        let text = String::from_utf8(out[".jjconflict/manifest.json"].content.clone()).unwrap();
        assert!(text.starts_with(r#"{"encoding":"oneiron.conflict-tree.v1","claim_id":"c1","base_tree""#), "field order kept");
    }

    #[test]
    fn a_file_standing_where_a_parent_of_the_path_is_goes() {
        let ours = tree(&[("dir", "a file"), ("other", "x")]);
        let out = draw_conflict_tree(&claim(&["dir/x"]), &BTreeMap::new(), &ours, &BTreeMap::new()).unwrap();
        assert!(!out.contains_key("dir"));
        assert!(out.contains_key("dir/x"));
        assert!(out.contains_key("other"));
    }

    #[test]
    fn a_side_holding_the_namespace_is_refused() {
        let ours = tree(&[(".jjconflict/x", "taken")]);
        assert!(draw_conflict_tree(&claim(&["a"]), &BTreeMap::new(), &ours, &BTreeMap::new()).is_err());
        assert_eq!(conflict_commit_message("c1"), "Conflict c1\n\nOneiron-Claim: c1\n");
    }
}
