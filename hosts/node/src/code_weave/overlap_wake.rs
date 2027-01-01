//! Who is told, and who is woken, when two writers' code meets.
//!
//! - [`ranges`]: where held code overlaps, and who of the writers on a stretch is told to go on.
//! - [`text`]: what another writer's words may look like in a reader's turn.
//! - [`queue`]: a wake that is neither lost nor told twice, and the place of work whose end nobody knows.
//! - [`routing`]: which one agent a change is for, and nobody where that is not one.
//! - [`provenance`]: which commits are the same change, proved by the trees.
//! - [`observer`]: a checkout outside the vault, seen whole or not at all.
//!
//! ADVICE ONLY. Nothing here holds, grants or refuses: a symbol hold of the merge queue is what binds, and where one
//! stands it alone says who goes first ([`ranges::By::Hold`]). Who pushed first is never asked. Code whose place is not
//! known is never taken for the whole file: nobody is ordered there, and both are told that it is not known.

pub mod observer;
pub mod provenance;
pub mod queue;
pub mod ranges;
pub mod routing;
pub mod text;
