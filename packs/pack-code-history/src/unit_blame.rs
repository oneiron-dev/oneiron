//! Blame by unit: for each unit of code at a commit, the commit that last changed it. Values in, values out.
//!
//! The plain definition: walk back from the tip while the parent holds the unit, at the same path, with the same
//! text; the last commit of that walk is the unit's. A file document is followed by its entity, not its path: a
//! rename is one document at a new path (since 0.2.0), so its units keep their history across it.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::Id;

use crate::forms::TreePath;

/// The units of one file content: each unit's name with the hash of its text.
pub type Units = BTreeMap<String, [u8; 32]>;

/// For each unit of the paths `followed` (entries of the tree at `tip`): its path, its name and its commit.
///
/// ONE pass from the tip towards the root. It stops when no unit is followed any more or `older` gives no commit
/// (the root, or a parent that is not there); what is still followed then is the last commit's.
///
/// COST: a step compares one tree entry for each path still followed and reads no file for that; `units` (a
/// file's read and parse) is asked once for each path at the tip and once for each followed path whose entry the
/// step's commit changed. No step touches a unit of a path its commit left alone. Reading a commit's tree is
/// `older`'s cost: a tree is stored whole, so a step costs its paths once.
pub fn blame_units<'t>(tip: Id, followed: impl IntoIterator<Item = (&'t String, &'t TreePath)>, mut older: impl FnMut() -> Option<(Id, BTreeMap<String, TreePath>)>, mut units: impl FnMut(&str, &TreePath) -> Units) -> Vec<(String, String, Id)> {
    // Each path still followed: its entry at the newest commit walked, and its units that are not blamed yet.
    // A path that holds no unit is followed by nobody: it would keep the walk going to the root for nothing.
    let mut open: BTreeMap<&String, (TreePath, Units)> = followed.into_iter().map(|(path, entry)| (path, (entry.clone(), units(path, entry)))).filter(|(_, (_, units))| !units.is_empty()).collect();
    let (mut blamed, mut newest) = (Vec::new(), tip);
    while !open.is_empty() {
        let Some((commit, tree)) = older() else { break };
        // Each file document of the older tree by its entity, once a step: a path is never looked for path by path.
        let documents: BTreeMap<Id, &TreePath> = tree.values().filter_map(|entry| match entry {
            TreePath::Document { file, .. } => Some((*file, entry)),
            TreePath::Bytes { .. } => None,
        }).collect();
        let held_before = |path: &str, entry: &TreePath| match entry {
            TreePath::Document { file, .. } => tree.get(path).filter(|held| matches!(held, TreePath::Document { file: older, .. } if older == file)).or_else(|| documents.get(file).copied()),
            TreePath::Bytes { .. } => tree.get(path),
        };
        let changed: Vec<&String> = open.iter().filter(|(path, (entry, _))| held_before(path, entry) != Some(entry)).map(|(path, _)| *path).collect();
        for path in changed {
            // The older side is read under the followed path: a unit's name is its definition's, never its path.
            let at = held_before(path, &open[path].0);
            let held = at.map(|entry| units(path, entry)).unwrap_or_default();
            let (entry, units_followed) = open.get_mut(path).expect("a followed path");
            // A unit the older commit holds otherwise, or not at all, was last changed by the newer one.
            units_followed.retain(|unit, hash| held.get(unit) == Some(hash) || {
                blamed.push((path.clone(), unit.clone(), newest));
                false
            });
            match at.filter(|_| !units_followed.is_empty()) {
                Some(at) => *entry = at.clone(),
                None => drop(open.remove(path)),
            }
        }
        newest = commit;
    }
    blamed.extend(open.into_iter().flat_map(|(path, (_, units))| units.into_keys().map(move |unit| (path.clone(), unit, newest))));
    blamed.sort();
    blamed
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("code.unit_blame_tests");
    const PATHS: [&str; 3] = ["a.rs", "b.rs", "c.rs"];

    /// A made-up file content is one byte: bits 0 to 2 say which of three units it holds, bits 3 to 5 the text of each.
    fn entry(content: u8) -> TreePath {
        TreePath::Bytes { hash: [content; 32], bytes: 1, mode: 0o100_644 }
    }

    fn units_of(entry: &TreePath) -> Units {
        let TreePath::Bytes { hash, .. } = entry else { unreachable!("the tests build trees of bytes") };
        (0..3u8).filter(|unit| hash[0] >> unit & 1 == 1).map(|unit| (format!("unit{unit}"), [hash[0] >> (3 + unit) & 1; 32])).collect()
    }

    fn id(number: usize) -> Id {
        Id::of(TEST, &[&(number as u64).to_le_bytes()])
    }

    /// A commit's tree: each of the three paths with a content, or absent.
    fn tree(contents: &[Option<u8>]) -> BTreeMap<String, TreePath> {
        PATHS.iter().zip(contents).filter_map(|(path, content)| Some(((*path).to_owned(), entry((*content)?)))).collect()
    }

    /// The plain definition, unit by unit: back from the tip while the parent holds the unit with the same text.
    fn plainly(chain: &[BTreeMap<String, TreePath>]) -> Vec<(String, String, Id)> {
        let tip = chain.len() - 1;
        let mut blamed = Vec::new();
        for (path, at_tip) in &chain[tip] {
            for (unit, hash) in units_of(at_tip) {
                let mut last = tip;
                while last > 0 && chain[last - 1].get(path).is_some_and(|entry| units_of(entry).get(&unit) == Some(&hash)) {
                    last -= 1;
                }
                blamed.push((path.clone(), unit, id(last)));
            }
        }
        blamed.sort();
        blamed
    }

    proptest! {
        /// The one pass answers what the plain definition answers, and asks for a file's units once for each path
        /// at the tip and at most once for each path a walked commit changed: never for a path it left alone.
        #[test]
        fn the_one_pass_blames_as_the_plain_definition_does_and_reads_only_the_files_a_commit_changed(contents in prop::collection::vec(prop::collection::vec(prop::option::weighted(0.8, 0u8..64), 3), 1..7)) {
            // Oldest first; the tip is the last.
            let chain: Vec<_> = contents.iter().map(|commit| tree(commit)).collect();
            let tip = chain.len() - 1;
            let (mut walked, mut asked) = (tip, 0usize);
            let older = || {
                walked = walked.checked_sub(1)?;
                Some((id(walked), chain[walked].clone()))
            };
            let blamed = blame_units(id(tip), &chain[tip], older, |_, entry| {
                asked += 1;
                units_of(entry)
            });
            prop_assert_eq!(&blamed, &plainly(&chain));
            let changed: usize = (walked..tip).map(|older| chain[tip].keys().filter(|path| chain[older].get(*path) != chain[older + 1].get(*path)).count()).sum();
            prop_assert!(asked <= chain[tip].len() + changed, "{asked} files read for {} paths at the tip and {changed} changes", chain[tip].len());
            // It stops when no unit is followed: no commit older than the oldest blamed one's parent is walked.
            let oldest = blamed.iter().filter_map(|(_, _, commit)| (0..=tip).find(|number| id(*number) == *commit)).min().unwrap_or(tip);
            prop_assert!(walked + 1 >= oldest, "walked to {walked}, the oldest blamed commit is {oldest}");
        }
    }
}
