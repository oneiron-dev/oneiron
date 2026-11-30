//! The slice in force of a child of two parents, A and B, in both orders of its ancestors
//! (`Slice::meet_in_force`, which `read::effective_slice` calls on the slices in force).

use super::*;

fn project(s: &str) -> ProjectId {
    ProjectId::of(&[b"slice-order", s.as_bytes()])
}
fn at(s: &str) -> Place {
    Place { project: Axis::One(project(s).0), ..Place::whole_world(world()) }
}
fn slice(places: &[&str]) -> Slice {
    Slice { places: Some(places.iter().map(|s| at(s)).collect()), powers: None }
}
/// The chain of C: C itself, then its parents A and B, then the root.
fn chain_of_c() -> ParentChain {
    ParentChain { ancestors: vec![(0, at("c")), (1, at("a")), (1, at("b")), (2, at("root"))] }
}

/// The brief's case: C's own slice names parent A, and each parent narrows to its own place. The
/// two places are apart, so C reaches nothing, whichever parent is met first (`CHOICE[T6]`).
#[test]
fn t6_a_child_naming_one_parent_while_each_parent_narrows_to_itself_reaches_nothing_in_either_order() {
    let own = slice(&["a"]);
    let (a, b) = (slice(&["a"]), slice(&["b"]));
    let ab = own.meet_in_force(&[a.clone(), b.clone()], &chain_of_c());
    assert_eq!(ab, own.meet_in_force(&[b, a], &chain_of_c()));
    assert_eq!(ab.places, Some(BTreeSet::new()));
}

/// The second reader's case: C's own slice names A, A narrows to C's place, B to its own. A met
/// first gave C's place, B met first gave nothing; met in either order now gives C's place.
#[test]
fn t6_a_parent_narrowed_to_the_childs_place_gives_the_same_slice_in_either_order() {
    let own = slice(&["a"]);
    let (a, b) = (slice(&["c"]), slice(&["b"]));
    let ab = own.meet_in_force(&[a.clone(), b.clone()], &chain_of_c());
    assert_eq!(ab, own.meet_in_force(&[b, a], &chain_of_c()));
    assert_eq!(ab.places, Some([at("c")].into()));
}
