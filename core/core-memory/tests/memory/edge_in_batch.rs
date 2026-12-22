//! Need SI-EDGE: an edge between two entities of a pack's own kind, put in the batch that puts them (a note's link
//! to another note, imported together). Only a reader of both ends reads the edge, and an erase of either end takes it.

use super::body_moves::{whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::scope::{level};

fn link(from: EntityId, to: EntityId) -> NewEdge {
    NewEdge { from, to, relation: Name::new("test.links_to"), weight: 1.0, place: whole(), level: level::PUBLIC, written_from: vec![] }
}
