//! The multilingual analyzer: text in, tokens by channel out, and the manifest whose hash says which
//! analyzer built a word index.
//!
//! [`analyzer`] is the old engine's `crates/oneiron-retrieval/src/analyzer/` folder, copied. The old
//! retrieval crate's other modules (cosine distance, score fusion, the vector index's entry point, the
//! pipeline) are not here. Names `core-base` for hex and no other crate of the core.

pub mod analyzer;
