//! The plan of a save, on values (`CV/fork.rs`, REWRITE): which paths of an area become forks under its ONE change.
//!
//! The old fork table kept one fork per file with a revision count and wrote a second save into the same fork
//! (the brief: a repeated save names the same change and writes no second fork). Here a path already saved under the
//! area's change is not read back again; every path a filler names must lie inside the repository (the one
//! containment grammar, `RepoRelativePath`), else the whole answer is refused: a filler names no path outside.

use crate::blueprint_values::RepoRelativePath;
use crate::forms::{ChangedPath, PathChange};
use std::collections::BTreeSet;

/// What one save does: the paths to read back (added or changed) and the paths removed, each once, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavePlan {
    pub read_back: Vec<String>,
    pub removed: Vec<String>,
}

impl SavePlan {
    pub fn is_empty(&self) -> bool {
        self.read_back.is_empty() && self.removed.is_empty()
    }

    /// Every path this save would write: what a drop would lose while it is not saved.
    pub fn unsaved(&self) -> Vec<String> {
        self.read_back.iter().chain(&self.removed).cloned().collect::<BTreeSet<_>>().into_iter().collect()
    }
}

/// The plan for `changed` (the filler's answer) when `saved` were saved under the area's change before. A path
/// named twice counts once; when a filler names one path both removed and changed, it is read back (the bytes
/// in the folder are what stands).
pub fn plan(changed: &[ChangedPath], saved: &[String]) -> Result<SavePlan, String> {
    let saved: BTreeSet<&str> = saved.iter().map(String::as_str).collect();
    let mut read_back = BTreeSet::new();
    let mut removed = BTreeSet::new();
    for one in changed {
        RepoRelativePath::parse(one.path.clone()).map_err(|refused| format!("a filler named a path outside the repository's rules: {refused}"))?;
        if saved.contains(one.path.as_str()) {
            continue;
        }
        match one.change {
            PathChange::Removed => removed.insert(one.path.clone()),
            PathChange::Added | PathChange::Changed => read_back.insert(one.path.clone()),
        };
    }
    let removed = removed.difference(&read_back).cloned().collect();
    Ok(SavePlan { read_back: read_back.into_iter().collect(), removed })
}
