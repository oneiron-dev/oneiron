//! The checkout-free reads of the code, in four levels, each over a PINNED snapshot and never over a worktree.
//!
//! - L0 [`snapshot`]: a tree named by its [`snapshot::ForkHash`], nine read-only verbs over it, and an overlay of
//!   unsaved writes that never reaches the snapshot.
//! - L1 [`bm25`] ranks symbols by words, [`pattern`] finds code by its shape.
//! - L2 [`chunk`] cuts a file at its items, never at a count of lines, and names each piece by its own text, so an
//!   index reads again only what changed.
//! - L3 [`graph`]: symbols held by cursors in their documents, what calls and imports what, and what a change reaches.
//!
//! [`syntax`] under them reads the items of Rust, TypeScript and JavaScript from their token trees. It is no compiler:
//! a name is resolved by where it stands and what its file imports, never by a type, and every answer built on that
//! says how many candidates it had.

pub mod bm25;
pub mod chunk;
pub mod graph;
pub mod pattern;
pub mod snapshot;
pub mod syntax;
