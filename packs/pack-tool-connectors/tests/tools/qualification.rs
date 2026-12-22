//! A qualification is of the exact candidate: the Owner's attestation is bound to the shapes of the declaration it
//! was made for. A tool admitted later, or a changed shape, waits for its own; while it waits, the shape that was
//! qualified goes on running.

use crate::harness::*;

const LIST: Op = Op("list_notes", "get", "Lists notes.");
