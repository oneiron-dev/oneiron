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
