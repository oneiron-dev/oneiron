//! The multilingual analyzer: text in, tokens by channel out, and the manifest whose hash says which
//! analyzer built a word index.
//!
//! [`analyzer`] is the old engine's `crates/oneiron-retrieval/src/analyzer/` folder, copied.
//! [`distance`] is the old retrieval crate's cosine distance (`src/distance.rs` and
//! `src/distance/prepared.rs`), copied: std and SIMD only. The old retrieval crate's other modules
//! (score fusion, the vector index's entry point, the pipeline) are not here. Names `core-base` for
//! hex and no other crate of the core.

pub mod analyzer;
pub mod distance;
