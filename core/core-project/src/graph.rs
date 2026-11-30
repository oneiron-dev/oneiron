//! Projects form a graph: "a sub-project may have two parents; each parent leader sits on its board
//! with a slice of authority no wider than its own" (ARCH-0079 `#stacking`; ARCH-0067 `#agents`:
//! "Projects nest by belongs_to to any depth, a DAG").
//!
//! The links are data ([`Links`]); a new link is checked for a cycle ([`check_no_cycle`]); the chain
//! of parents that Setting and Grant are handed is made here ([`chain_from_links`]); and a slice is
//! compared with its parents' along that chain ([`inside_along`], [`Slice::fits_under`]).

use crate::revision::Slice;
use crate::{ProjectId, words};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Axis, Place};
use core_scope::ParentChain;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One project's link record: where its rows sit, and its parents in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub place: Place,
    pub parents: Vec<ProjectId>,
}

/// The links of every project, as the Gate or [`crate::read::links`] reads them.
pub type Links = BTreeMap<ProjectId, Link>;

/// Refused when giving `child` the parents `parents` would close a cycle: a parent is the child, or
/// the child is an ancestor of a parent. "Stored parent links still pass the local ancestor walk,
/// which refuses a cycle" (ARCH-0067 `#project-history-built`, "Parents").
pub fn check_no_cycle(links: &Links, child: ProjectId, parents: &[ProjectId]) -> Result<(), Refusal> {
    let mut seen = BTreeSet::new();
    let mut walk: Vec<ProjectId> = parents.to_vec();
    while let Some(p) = walk.pop() {
        if p == child {
            return Err(Refusal::new(words::CYCLE, "the new link would make the project its own ancestor"));
        }
        if !seen.insert(p) {
            continue;
        }
        if let Some(link) = links.get(&p) {
            walk.extend(link.parents.iter().copied());
        }
    }
    Ok(())
}

/// The chain of parents of `project` as Scope's value: the project itself at distance 0, then every
/// ancestor once, at its shortest distance, ordered by distance and then by place.
///
/// A graph reaches one ancestor by two paths of different length; the chain keeps the shorter, and
/// orders equal distances by place, not by the order of reading, so two machines give the same
/// chain (scope's point scope-10, its gaps (a) and (b), answered here).
// TRIAL[project-5]: ParentChain holds places, not projects, and a place names one project; the shortest distance and the order by place are this build's rule.
pub fn chain_from_links(project: ProjectId, links: &Links) -> Result<ParentChain, Refusal> {
    let own = links.get(&project).ok_or_else(|| Refusal::new(words::UNKNOWN_PROJECT, "the project has no link record"))?;
    let mut distance: BTreeMap<ProjectId, u32> = BTreeMap::new();
    distance.insert(project, 0);
    let mut queue = VecDeque::from([(project, 0u32)]);
    while let Some((p, d)) = queue.pop_front() {
        let link = links.get(&p).ok_or_else(|| Refusal::new(words::UNKNOWN_PROJECT, "a parent on the chain has no link record"))?;
        for parent in &link.parents {
            if *parent == project {
                return Err(Refusal::new(words::CYCLE, "the project is its own ancestor: a cycle serves no authority"));
            }
            if !distance.contains_key(parent) {
                distance.insert(*parent, d + 1);
                queue.push_back((*parent, d + 1));
            }
        }
    }
    let mut ancestors: Vec<(u32, Place)> = Vec::with_capacity(distance.len());
    for (p, d) in &distance {
        let place = if *p == project { own.place } else { links.get(p).map(|l| l.place).ok_or_else(|| Refusal::new(words::UNKNOWN_PROJECT, "a parent has no link record"))? };
        ancestors.push((*d, place));
    }
    ancestors.sort();
    Ok(ParentChain { ancestors })
}

/// "Inside this sub-project and therefore inside its parent": true when `place` is inside `outer`,
/// or would be if its project axis named one of the ancestors on `chain` instead of its own project.
///
/// Scope's `Place` cannot say this: its project axis is one id or the whole, so a sub-project's
/// place is apart from its parent's (scope's test `a_sub_project_is_not_inside_its_parent_by_place`).
// TRIAL[project-6]: Place lacks "inside a sub-project, so inside its parents"; built here over the chain, and it belongs in Scope.
pub fn inside_along(place: &Place, outer: &Place, chain: &ParentChain) -> bool {
    place.is_inside(outer)
        || chain
            .ancestors
            .iter()
            .filter(|(d, _)| *d > 0)
            .any(|(_, a)| Place { project: a.project, ..*place }.is_inside(outer))
}

/// The meet of two places along a chain: the plain meet, or, when one names an ancestor's project
/// on the project axis, the meet of the other three keys with the narrower project kept.
fn meet_along(a: &Place, b: &Place, chain: &ParentChain) -> Option<Place> {
    if let Some(m) = a.stricter(b) {
        return Some(m);
    }
    let is_ancestor = |axis: &Axis| chain.ancestors.iter().any(|(d, p)| *d > 0 && p.project == *axis);
    if is_ancestor(&b.project) {
        let m = Place { project: b.project, ..*a }.stricter(b)?;
        return Some(Place { project: a.project, ..m });
    }
    if is_ancestor(&a.project) {
        let m = Place { project: a.project, ..*b }.stricter(a)?;
        return Some(Place { project: b.project, ..m });
    }
    None
}

impl Slice {
    /// PJ-3: true when this slice is no wider than `parent`'s: every place inside one of the
    /// parent's (along the chain of the project this slice belongs to), every power one of the
    /// parent's.
    pub fn fits_under(&self, parent: &Slice, chain: &ParentChain) -> bool {
        let places = match (&self.places, &parent.places) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(mine), Some(theirs)) => mine.iter().all(|p| theirs.iter().any(|q| inside_along(p, q, chain))),
        };
        let powers = match (&self.powers, &parent.powers) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(mine), Some(theirs)) => mine.is_subset(theirs),
        };
        places && powers
    }

    /// The meet of two slices: what both reach, with the powers both hold. Places that share
    /// nothing drop out, so the meet of two slices in different places reaches nothing.
    pub fn meet(&self, other: &Slice, chain: &ParentChain) -> Slice {
        let places = match (&self.places, &other.places) {
            (None, x) | (x, None) => x.clone(),
            (Some(a), Some(b)) => Some(a.iter().flat_map(|p| b.iter().filter_map(move |q| meet_along(p, q, chain))).collect()),
        };
        let powers: Option<BTreeSet<Name>> = match (&self.powers, &other.powers) {
            (None, x) | (x, None) => x.clone(),
            (Some(a), Some(b)) => Some(a.intersection(b).cloned().collect()),
        };
        Slice { places, powers }
    }

    /// True when the slice reaches no place or holds no power.
    pub fn is_empty(&self) -> bool {
        self.places.as_ref().is_some_and(|p| p.is_empty()) || self.powers.as_ref().is_some_and(|p| p.is_empty())
    }
}
