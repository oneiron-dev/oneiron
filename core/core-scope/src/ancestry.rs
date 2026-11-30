//! Comparing places along a project's ancestry (card T6; SC21, SC23).
//!
//! A `Place` names one project or the whole, so by itself a sub-project's place is apart from its
//! parent's. Projects form a graph, and a [`ParentChain`] is the answer to "what is this project
//! under": the project itself at distance 0 and every ancestor. Here is the ONE comparison along
//! it, [`relation_along`], with its two halves [`inside_along`] and [`meet_along`]; Project's
//! slices and Setting's walk call these and write no walk of their own.
// CHOICE[T6]: one comparison along the ancestry, in Scope. A place is read along a chain only when it sits in the chain's own project; a child of two parents is inside each of them, and a value set along the chain is the strictest over all of them (`stricter::strictest_along`).

use crate::{Axis, ParentChain, Place, Relation};
use core_base::fingerprint::Id;
use std::collections::BTreeMap;

impl ParentChain {
    /// Every project on the chain once, at its shortest distance, nearest first and then by id: the
    /// same list on every machine, whatever order the chain was put together in.
    pub fn projects(&self) -> Vec<(u32, Id)> {
        let mut nearest: BTreeMap<Id, u32> = BTreeMap::new();
        for (distance, place) in &self.ancestors {
            if let Axis::One(project) = place.project {
                let d = nearest.entry(project).or_insert(*distance);
                *d = (*d).min(*distance);
            }
        }
        let mut projects: Vec<(u32, Id)> = nearest.into_iter().map(|(p, d)| (d, p)).collect();
        projects.sort();
        projects
    }

    /// True when `place` sits in the chain's own project (the one at distance 0).
    fn is_of(&self, place: &Place) -> bool {
        matches!(place.project, Axis::One(_)) && self.ancestors.iter().any(|(d, own)| *d == 0 && own.project == place.project)
    }

    fn is_ancestor(&self, project: &Axis) -> bool {
        self.ancestors.iter().any(|(d, a)| *d > 0 && a.project == *project)
    }
}

/// "Inside this sub-project and therefore inside its parents": true when `place` is inside
/// `outer`, or sits in the chain's own project and would be inside `outer` at one of the
/// ancestors. The other three keys are compared as they are. A place of any other project is not
/// read along this chain: a chain proves the descent of its own project and of no other.
pub fn inside_along(place: &Place, outer: &Place, chain: &ParentChain) -> bool {
    place.is_inside(outer) || (chain.is_of(place) && chain.is_ancestor(&outer.project) && Place { project: outer.project, ..*place }.is_inside(outer))
}

/// The one comparison of two places along a chain of parents.
pub fn relation_along(a: &Place, b: &Place, chain: &ParentChain) -> Relation {
    match (inside_along(a, b, chain), inside_along(b, a, chain)) {
        (true, true) => Relation::Same,
        (true, false) => Relation::Inside,
        (false, true) => Relation::Contains,
        (false, false) => Relation::Apart,
    }
}

/// The stricter of two places along a chain: the plain meet, or, when one sits in the chain's own
/// project and the other at an ancestor, the meet of the other three keys at the narrower project.
pub fn meet_along(a: &Place, b: &Place, chain: &ParentChain) -> Option<Place> {
    let under = |low: &Place, high: &Place| {
        let lifted = (chain.is_of(low) && chain.is_ancestor(&high.project)).then(|| Place { project: high.project, ..*low })?;
        Some(Place { project: low.project, ..lifted.stricter(high)? })
    };
    a.stricter(b).or_else(|| under(a, b)).or_else(|| under(b, a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope.ancestry");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn at(project: &str) -> Place {
        Place { project: Axis::One(id(project)), ..Place::whole_world(id("world")) }
    }
    fn facet(place: Place, f: &str) -> Place {
        Place { facet: Axis::One(id(f)), ..place }
    }

    #[test]
    fn t6_a_place_compares_along_the_chain_of_its_own_project_and_of_no_other() {
        // A diamond: sub under left and right, both under root.
        let chain = ParentChain { ancestors: vec![(0, at("sub")), (1, at("left")), (1, at("right")), (2, at("root"))] };
        assert_eq!(relation_along(&at("sub"), &at("root"), &chain), Relation::Inside);
        assert_eq!(relation_along(&at("root"), &at("sub"), &chain), Relation::Contains);
        assert_eq!(relation_along(&at("sub"), &at("sub"), &chain), Relation::Same);
        // A child of two parents is inside each of them.
        assert!(inside_along(&at("sub"), &at("left"), &chain) && inside_along(&at("sub"), &at("right"), &chain));
        // The chain proves nothing between two ancestors, and nothing for a project that is not its own.
        assert_eq!(relation_along(&at("left"), &at("root"), &chain), Relation::Apart);
        assert_eq!(relation_along(&at("stranger"), &at("root"), &chain), Relation::Apart);
        assert_eq!(meet_along(&at("stranger"), &at("root"), &chain), None);
        // The other three keys stay within the parent's bounds (SC21).
        let (sub_f, left_f, left_g) = (facet(at("sub"), "f"), facet(at("left"), "f"), facet(at("left"), "g"));
        assert!(inside_along(&sub_f, &left_f, &chain) && inside_along(&sub_f, &at("left"), &chain));
        assert!(!inside_along(&sub_f, &left_g, &chain) && !inside_along(&at("sub"), &left_f, &chain));
        // The meet is the same both ways round, at the narrower project.
        assert_eq!(meet_along(&at("sub"), &left_f, &chain), Some(sub_f));
        assert_eq!(meet_along(&left_f, &at("sub"), &chain), Some(sub_f));
        assert_eq!(meet_along(&sub_f, &left_g, &chain), None);
        // No chain, no descent: a failed read of the chain is handed in as an empty one and proves nothing (SC23).
        assert_eq!(relation_along(&at("sub"), &at("root"), &ParentChain::default()), Relation::Apart);
    }

    #[test]
    fn t6_an_ancestor_reached_by_two_paths_stands_once_and_the_order_is_the_same_on_every_machine() {
        let one = ParentChain { ancestors: vec![(0, at("sub")), (1, at("left")), (2, at("root")), (1, at("right")), (1, at("root"))] };
        let other = ParentChain { ancestors: one.ancestors.iter().rev().copied().collect() };
        assert_eq!(one.projects(), other.projects());
        assert_eq!(one.nearest_first(), other.nearest_first());
        let projects = one.projects();
        assert_eq!(projects.len(), 4);
        assert_eq!(projects[0], (0, id("sub")));
        assert!(projects.contains(&(1, id("root"))), "the shorter of two paths is kept");
        assert_eq!(one.nearest_first().len(), 4);
        assert_eq!(one.nearest_first()[0], at("sub"));
    }
}
