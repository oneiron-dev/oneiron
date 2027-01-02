//! Which commits are one and the same change, proved by their trees alone.
//!
//! Commit C is a copy of commit S when both change the same paths, each from the same entry to the same entry: mode
//! and object name, before and after. Nothing else is asked. A subject, an author, a date or a patch's own hash is
//! what somebody wrote, and two commits that agree in all of them can still be two changes. What is not proved, or is
//! proved of more than one, is not known: `None`, and nobody builds on it.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use crate::code_weave::git_object::{
    GitOid, ObjectKind, TreeEntry, list_tree, parse_commit, read_objects, run,
};

/// A path's entry before and after a commit.
type Change = (Option<TreeEntry>, Option<TreeEntry>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub parents: Vec<GitOid>,
    pub tree: BTreeMap<Vec<u8>, TreeEntry>,
}

/// Some commits with their trees.
#[derive(Clone, Debug, Default)]
pub struct History(pub BTreeMap<GitOid, Commit>);

/// What is proved of the commits of a branch over its base.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProvenanceSet {
    /// For each path as it stands at the tip: the one commit that brought it to just this entry.
    pub origins: BTreeMap<Vec<u8>, GitOid>,
    /// For each path the branch changed: the last commit of the base that changed it.
    pub bases: BTreeMap<Vec<u8>, GitOid>,
    /// Commits of the branch that are commits of its older tip, made again.
    pub rebased: BTreeMap<GitOid, GitOid>,
    /// Commits of the branch that are commits of another line.
    pub cherry_picks: BTreeMap<GitOid, GitOid>,
    /// Commits of the branch that stand in the target, as themselves or as a copy: where they landed.
    pub landed: BTreeMap<GitOid, GitOid>,
}

/// The tips a provenance set is read from.
#[derive(Clone, Copy, Debug)]
pub struct Tips<'a> {
    pub branch: GitOid,
    pub base: GitOid,
    /// Where the branch stood before it was rewritten.
    pub before: Option<GitOid>,
    pub target: Option<GitOid>,
    /// Other lines a commit could have been taken from.
    pub others: &'a [GitOid],
}

impl History {
    /// Reads the commits that `tips` reach, at most `most`. More than that is an error and never a part of the truth.
    pub fn read(repo: &Path, tips: &[GitOid], most: usize) -> io::Result<History> {
        let limit = format!("--max-count={}", most + 1);
        let args = ["rev-list".to_owned(), limit]
            .into_iter()
            .chain(tips.iter().map(GitOid::to_string));
        let listed = run(repo, args)?;
        let oids: BTreeSet<GitOid> = String::from_utf8_lossy(&listed)
            .lines()
            .filter_map(GitOid::parse)
            .collect();
        if oids.len() > most {
            return Err(io::Error::other(format!(
                "more than {most} commits: their provenance is not read"
            )));
        }
        let mut commits = BTreeMap::new();
        for (oid, raw) in read_objects(repo, ObjectKind::Commit, &oids)? {
            let read = parse_commit(&raw).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{oid} does not read as a commit"),
                )
            })?;
            commits.insert(
                oid,
                Commit {
                    parents: read.parents,
                    tree: list_tree(repo, oid)?,
                },
            );
        }
        Ok(History(commits))
    }

    /// What a commit changed. `None` for one that says nothing by itself: a merge, one that changed nothing, one whose
    /// parent is not here.
    fn changes(&self, oid: GitOid) -> Option<BTreeMap<&[u8], Change>> {
        let commit = self.0.get(&oid)?;
        let before = match commit.parents[..] {
            [] => None,
            [parent] => Some(&self.0.get(&parent)?.tree),
            _ => return None,
        };
        let paths: BTreeSet<&[u8]> = before
            .into_iter()
            .flat_map(BTreeMap::keys)
            .chain(commit.tree.keys())
            .map(Vec::as_slice)
            .collect();
        let changes = paths.into_iter().map(|path| {
            (
                path,
                (
                    before.and_then(|before| before.get(path)).copied(),
                    commit.tree.get(path).copied(),
                ),
            )
        });
        let changes: BTreeMap<_, _> = changes.filter(|(_, (was, now))| was != now).collect();
        (!changes.is_empty()).then_some(changes)
    }

    /// The one commit among `among` that `oid` is a copy of.
    pub fn copy_of(&self, oid: GitOid, among: &BTreeSet<GitOid>) -> Option<GitOid> {
        let changes = self.changes(oid)?;
        let mut same = among
            .iter()
            .copied()
            .filter(|other| *other != oid && self.changes(*other).as_ref() == Some(&changes));
        let one = same.next()?;
        same.next().is_none().then_some(one)
    }

    /// Every commit a tip reaches, itself among them.
    fn reach(&self, tip: GitOid) -> BTreeSet<GitOid> {
        let (mut found, mut waits) = (BTreeSet::new(), vec![tip]);
        while let Some(oid) = waits.pop() {
            if found.insert(oid) {
                waits.extend(
                    self.0
                        .get(&oid)
                        .into_iter()
                        .flat_map(|commit| &commit.parents),
                );
            }
        }
        found
    }

    /// The one commit that `tip` reaches and that gave `path` the entry it has there: every way back from the tip ends
    /// at it. `None` where two ways end at two.
    fn origin(&self, tip: GitOid, path: &[u8]) -> Option<GitOid> {
        let entry = self.0.get(&tip)?.tree.get(path).copied();
        let (mut ends, mut seen, mut waits) = (BTreeSet::new(), BTreeSet::new(), vec![tip]);
        while let Some(oid) = waits.pop() {
            if !seen.insert(oid) {
                continue;
            }
            // A parent that was not read: where the entry came from is beyond what is known.
            let parents = self
                .0
                .get(&oid)?
                .parents
                .iter()
                .map(|parent| Some((*parent, self.0.get(parent)?)))
                .collect::<Option<Vec<_>>>()?;
            let same: Vec<GitOid> = parents
                .into_iter()
                .filter(|(_, commit)| commit.tree.get(path).copied() == entry)
                .map(|(parent, _)| parent)
                .collect();
            if same.is_empty() {
                ends.insert(oid);
            }
            waits.extend(same);
        }
        if ends.len() == 1 {
            ends.pop_first()
        } else {
            None
        }
    }

    /// What is proved of a branch.
    pub fn provenance(&self, tips: Tips<'_>) -> ProvenanceSet {
        let base = self.reach(tips.base);
        let own: BTreeSet<GitOid> = self.reach(tips.branch).difference(&base).copied().collect();
        let beyond = |tip: GitOid| {
            self.reach(tip)
                .difference(&base)
                .filter(|oid| !own.contains(oid))
                .copied()
                .collect::<BTreeSet<_>>()
        };
        let (Some(tip), Some(stands)) = (self.0.get(&tips.branch), self.0.get(&tips.base)) else {
            return ProvenanceSet::default();
        };
        let changed = tip
            .tree
            .keys()
            .chain(stands.tree.keys())
            .filter(|path| tip.tree.get(*path) != stands.tree.get(*path))
            .collect::<BTreeSet<_>>();
        let copies = |among: &BTreeSet<GitOid>| {
            own.iter()
                .filter_map(|oid| Some((*oid, self.copy_of(*oid, among)?)))
                .collect::<BTreeMap<_, _>>()
        };
        let others: BTreeSet<GitOid> = tips.others.iter().flat_map(|tip| beyond(*tip)).collect();
        let target = tips
            .target
            .map(|target| self.reach(target))
            .unwrap_or_default();
        let mut landed = copies(&target.difference(&own).copied().collect());
        landed.extend(own.intersection(&target).map(|oid| (*oid, *oid)));
        ProvenanceSet {
            origins: tip
                .tree
                .keys()
                .filter_map(|path| Some((path.clone(), self.origin(tips.branch, path)?)))
                .collect(),
            bases: changed
                .into_iter()
                .filter_map(|path| {
                    Some((
                        path.clone(),
                        self.origin(tips.base, path)
                            .filter(|_| stands.tree.contains_key(path))?,
                    ))
                })
                .collect(),
            rebased: tips
                .before
                .map(|before| copies(&beyond(before)))
                .unwrap_or_default(),
            cherry_picks: copies(&others),
            landed,
        }
    }
}
