//! A chain establishes ancestry only for its own project. Project and Setting
//! share this comparison when a child has several parents (T6, SC21, SC23).
// CHOICE[T6]: one comparison along the ancestry, in Scope. A place is read along a chain only when it sits in the chain's own project; a child of two parents is inside each of them, and a value set along the chain is the strictest over all of them (`stricter::strictest_along`).

use crate::{Axis, ParentChain, Place};
use core_base::fingerprint::Id;
use std::collections::BTreeMap;

// Compare by shortest path, then by value so ties agree on every machine.
fn nearest<T: Ord>(entries: impl Iterator<Item = (u32, T)>) -> Vec<(u32, T)> {
    let mut distances = BTreeMap::new();
    for (distance, key) in entries {
        let best = distances.entry(key).or_insert(distance);
        *best = (*best).min(distance);
    }
    let mut ordered: Vec<_> = distances.into_iter().map(|(key, d)| (d, key)).collect();
    ordered.sort_unstable();
    ordered
}

impl ParentChain {
    /// Each place once at its shortest distance, with ties ordered by place.
    pub fn nearest_first(&self) -> Vec<Place> {
        nearest(self.ancestors.iter().copied()).into_iter().map(|(_, place)| place).collect()
    }

    /// Each project once at its shortest distance, with ties ordered by id.
    pub fn projects(&self) -> Vec<(u32, Id)> {
        nearest(self.ancestors.iter().filter_map(|(distance, place)| {
            let Axis::One(project) = place.project else { return None };
            Some((*distance, project))
        }))
    }

    fn lift(&self, low: &Place, high: &Place) -> Option<Place> {
        let own = matches!(low.project, Axis::One(_))
            && self.ancestors.iter().any(|(d, p)| *d == 0 && p.project == low.project);
        let above = self.ancestors.iter().any(|(d, p)| *d > 0 && p.project == high.project);
        (own && above).then_some(Place { project: high.project, ..*low })
    }
}

/// Test containment at this place or an ancestor, keeping the other three keys.
pub fn inside_along(place: &Place, outer: &Place, chain: &ParentChain) -> bool {
    place.is_inside(outer) || chain.lift(place, outer).is_some_and(|p| p.is_inside(outer))
}

/// The stricter of two places along a chain: the plain meet, or, when one sits in the chain's own
/// project and the other at an ancestor, the meet of the other three keys at the narrower project.
pub fn meet_along(a: &Place, b: &Place, chain: &ParentChain) -> Option<Place> {
    let under = |low: &Place, high: &Place| {
        let lifted = chain.lift(low, high)?;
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
        assert!(inside_along(&at("sub"), &at("root"), &chain));
        assert!(!inside_along(&at("root"), &at("sub"), &chain));
        assert!(inside_along(&at("sub"), &at("sub"), &chain));
        // A child of two parents is inside each of them.
        assert!(inside_along(&at("sub"), &at("left"), &chain) && inside_along(&at("sub"), &at("right"), &chain));
        // The chain proves nothing between two ancestors, and nothing for a project that is not its own.
        for apart in [at("left"), at("stranger")] {
            assert!(!inside_along(&apart, &at("root"), &chain));
            assert!(!inside_along(&at("root"), &apart, &chain));
        }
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
        assert!(!inside_along(&at("sub"), &at("root"), &ParentChain::default()));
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
