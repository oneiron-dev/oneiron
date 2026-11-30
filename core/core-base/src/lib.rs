//! `core-base`: the two rules of form that every crate of the core names.
//!
//! - [`fingerprint`]: the versioned rule from bytes to an id (`Id`, `Purpose`, `typed_id!`, `file_hash`),
//!   and the one canonical byte form of a record (`canonical_bytes`).
//! - [`register`]: how a name is declared once and kept stable (`Name`, `Register`, `Refusal`, the `Life`
//!   table, `#[derive(Words)]` for a closed list of words).
//! - [`hex`]: hex text with one case policy (lowercase is canonical); the one place hex is written or read.
//!
//! Nothing else lives here. No list of every notion's purposes or names: each notion and pack declares its
//! own, and the build checks for a duplicate where declarations are joined. A change in this crate checks
//! the whole workspace again, so it stays small and changes rarely.

pub mod fingerprint;
pub mod hex;
pub mod register;

// `typed_id!` is exported at the crate root and names `$crate::Id` and `$crate::Purpose`.
pub use fingerprint::{Id, Purpose};
