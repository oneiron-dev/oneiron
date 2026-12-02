//! Pack `code-history`: what the vault keeps of a repository's code and of how it came to be.
//!
//! This run ports the pure parts ahead of the pack's first build (values in, values out); the declaration,
//! the body and the verbs are the spine's. `PORTED.md` beside this crate says what each module stands for.

pub mod code_locator;
pub mod cjs_symbols;
pub mod code_refusal;
pub mod commit_chain;
pub mod conflict_claim;
pub mod file_mode;
pub mod line_index;
pub mod repository_path;
pub mod rust_symbols;
pub mod semantic_diff;
pub mod tree_partition;
