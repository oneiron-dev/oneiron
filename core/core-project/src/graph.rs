//! Projects form a graph: "a sub-project may have two parents; each parent leader sits on its board
//! with a slice of authority no wider than its own" (ARCH-0079 `#stacking`; ARCH-0067 `#agents`:
//! "Projects nest by belongs_to to any depth, a DAG").
//!
//! The links are data ([`Links`]) and [`walk_up`] is the one walk of them: a new link is checked for
//! a cycle ([`check_no_cycle`]); the chain of parents that Setting and Grant are handed is made here
//! ([`chain_from_links`]); and a slice is compared with its parents' along that chain by Scope's one
//! comparison (`core_scope::ancestry`), in [`Slice::fits_under`] and [`Slice::meet`].

use crate::revision::Slice;
use crate::{ProjectId, words};
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_scope::ParentChain;
use core_scope::ancestry::{inside_along, meet_along};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One project's link record: where its rows sit, and its parents in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub place: Place,
    pub parents: Vec<ProjectId>,
}

/// The links of every project, as the Gate or [`crate::read::links`] reads them.
pub type Links = BTreeMap<ProjectId, Link>;

/// The order in which [`walk_up`] reaches projects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkOrder {
    /// Nearest first (a queue, each project's parents in their stored order): each project is
    /// reached at its shortest distance. The chain and its refusals read this order.
    Nearest,
    /// Depth first, a project's last parent first (a stack). The cycle check and the fold of the
    /// slices in force read this order.
    LastParentFirst,
}

/// The one walk of the project graph: from `starts`, by parents, each project once, in `order`.
/// `visit` sees each project when it is first reached, with its link record (`None` when there is
/// none), and may end the walk with a refusal. Returns the projects in the order reached, each with
/// its distance from a start; in the order [`WalkOrder::Nearest`] that distance is the shortest.
// CHOICE[T6]: the graph is Project's data, so Project walks it, once, here; the compare of places along the chain it gives is Scope's (`core_scope::ancestry`).
// PORTED FROM crates/oneiron/src/workspace_roster/project/branch.rs, edges.rs and fold/ancestry.rs @ fc850abbb26: parent links and the ancestor walk that refuses a cycle, rewritten for a graph (card T6). PJ7 (FIX 11087, 11753, a lead answers only inside its effective slice): `read::effective_slice` and `Slice::fits_under`, tests `pj_3_a_sub_projects_slice_of_authority_is_no_wider_than_each_parents`, `t6_an_unrelated_project_cannot_borrow_a_chain`.
pub fn walk_up(
    starts: &[ProjectId],
    links: &Links,
    order: WalkOrder,
    mut visit: impl FnMut(ProjectId, Option<&Link>) -> Result<(), Refusal>,
) -> Result<Vec<(ProjectId, u32)>, Refusal> {
    let mut seen = BTreeSet::new();
    let mut reached = Vec::new();
    let mut pending: VecDeque<(ProjectId, u32)> = starts.iter().map(|s| (*s, 0)).collect();
    while let Some((p, d)) = match order {
        WalkOrder::Nearest => pending.pop_front(),
        WalkOrder::LastParentFirst => pending.pop_back(),
    } {
        if !seen.insert(p) {
            continue;
        }
        let link = links.get(&p);
        visit(p, link)?;
        reached.push((p, d));
        let parents = link.map(|l| l.parents.as_slice()).unwrap_or_default();
        pending.extend(parents.iter().filter(|q| !seen.contains(*q)).map(|q| (*q, d + 1)));
    }
    Ok(reached)
}

/// Refused when giving `child` the parents `parents` would close a cycle: a parent is the child, or
/// the child is an ancestor of a parent. One walk from all the parents, which ends at the child.
/// "Stored parent links still pass the local ancestor walk, which refuses a cycle" (ARCH-0067
/// `#project-history-built`, "Parents").
pub fn check_no_cycle(links: &Links, child: ProjectId, parents: &[ProjectId]) -> Result<(), Refusal> {
    let refuse_child = |p: ProjectId, _: Option<&Link>| match p == child {
        true => Err(Refusal::new(words::CYCLE, "the new link would make the project its own ancestor")),
        false => Ok(()),
    };
    walk_up(parents, links, WalkOrder::LastParentFirst, refuse_child).map(drop)
}

/// The chain of parents of `project` as Scope's value: the project itself at distance 0, then every
/// ancestor once, at its shortest distance, ordered by distance and then by place. Refused for a
/// project on the chain with no link record and for a cycle back to `project`, in the base's order:
/// the projects reached are checked by id, and the first that fails gives the refusal, with the
/// base's words.
///
/// A graph reaches one ancestor by two paths of different length; the chain keeps the shorter, and
/// orders equal distances by place, not by the order of reading, so two machines give the same
/// chain: Scope's rule for a chain (`ParentChain::projects`, `ParentChain::nearest_first`).
pub fn chain_from_links(project: ProjectId, links: &Links) -> Result<ParentChain, Refusal> {
    let mut reached = walk_up(&[project], links, WalkOrder::Nearest, |_, _| Ok(()))?;
    reached.sort();
    let mut ancestors = Vec::with_capacity(reached.len());
    for (p, d) in reached {
        let link = links.get(&p).ok_or_else(|| Refusal::new(words::UNKNOWN_PROJECT, "a project on the chain has no link record"))?;
        if link.parents.contains(&project) {
            return Err(Refusal::new(words::CYCLE, "the project is its own ancestor: a cycle serves no authority"));
        }
        ancestors.push((d, link.place));
    }
    ancestors.sort();
    Ok(ParentChain { ancestors })
}

/// The ancestors of `project` in the order the fold of the slices in force reads them: depth first,
/// a project's last parent first (the project itself not among them).
pub fn ancestors(links: &Links, project: ProjectId) -> Vec<ProjectId> {
    let reached = walk_up(&[project], links, WalkOrder::LastParentFirst, |_, _| Ok(())).unwrap_or_default();
    reached.into_iter().map(|(p, _)| p).filter(|p| *p != project).collect()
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
    /// nothing drop out, so the meet of two slices in different places reaches nothing. The same
    /// both ways round, as Scope's `meet_along` is.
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

    /// The slice in force: this slice (the project's own) met with each ancestor's, the same
    /// whatever order `ancestors` comes in. Scope's meet of two places is the same both ways round,
    /// but a fold of three is not when an ancestor's slice names the chain's own project: the own
    /// slice at a parent's place meets that place down to the chain's own, which then sits inside
    /// a second parent, while met with the second parent first it reaches nothing. So the
    /// ancestors are met in ONE order that their values alone decide: those whose slices name the
    /// chain's own project first, then the others, each group sorted by value. Every order gives
    /// a slice no wider than each ancestor's (a meet only narrows); this one is the same on every
    /// machine, whatever order the caller read the ancestors in.
    // CHOICE[T6]: "A parent's narrowing can remove the child's authority. It never widens the child" (ARCH-0067 `#project-history-built`, "Parents"), and PJ-3 "a sub-project's slice of authority is no wider than each parent's": each parent's slice is met, and two parents narrowed to their own places, which are apart, leave a child of both no place (Scope's meet of two places apart is nothing; the trial gave one parent's place, by the order of the walk). Whether such a child keeps its own place is a question for the design (NOTES.md, T6-TWO-PARENTS).
    pub fn meet_in_force(&self, ancestors: &[Slice], chain: &ParentChain) -> Slice {
        let names_own = |s: &Slice| s.places.as_ref().is_some_and(|ps| ps.iter().any(|p| chain.ancestors.iter().any(|(d, own)| *d == 0 && own.project == p.project)));
        let mut by_value: Vec<&Slice> = ancestors.iter().collect();
        by_value.sort_by(|a, b| (&a.places, &a.powers).cmp(&(&b.places, &b.powers)));
        let (first, rest): (Vec<&Slice>, Vec<&Slice>) = by_value.into_iter().partition(|s| names_own(s));
        first.into_iter().chain(rest).fold(self.clone(), |slice, a| slice.meet(a, chain))
    }

    /// True when the slice reaches no place or holds no power.
    pub fn is_empty(&self) -> bool {
        self.places.as_ref().is_some_and(|p| p.is_empty()) || self.powers.as_ref().is_some_and(|p| p.is_empty())
    }
}
