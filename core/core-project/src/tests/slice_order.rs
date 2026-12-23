//! The slice in force of a child of two parents, A and B, in both orders of its ancestors
//! (`Slice::meet_in_force`, which `read::effective_slice` calls on the slices in force).

use super::*;

fn project(s: &str) -> ProjectId {
    ProjectId::of(&[b"slice-order", s.as_bytes()])
}
fn at(s: &str) -> Place {
    Place { project: Axis::One(project(s).0), ..Place::whole_world(world()) }
}
/// The chain of C: C itself, then its parents A and B, then the root.
fn chain_of_c() -> ParentChain {
    ParentChain { ancestors: vec![(0, at("c")), (1, at("a")), (1, at("b")), (2, at("root"))] }
}
fn slice(places: &[&str]) -> Slice {
    Slice { places: Some(places.iter().map(|s| at(s)).collect()), powers: None }
}

// A parent's narrowed places must narrow a child born with the whole vault.
#[test]
fn meeting_a_whole_vault_places_slice_with_a_parents_narrowed_places_gives_the_narrowed_places() {
    let whole = Slice { places: None, powers: None };
    let narrowed = slice(&["a"]);
    assert_eq!(whole.meet_in_force(&[narrowed.clone()], &chain_of_c()).places, narrowed.places);
    assert_eq!(narrowed.meet(&whole, &chain_of_c()).places, Some([at("a")].into()));
}
