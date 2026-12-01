//! cargo-fuzz (rung 2, a sampler): a file under `fuzz/fuzz_targets/` that holds `fuzz_target!(` is one property,
//! "this never crashes", named by the file's stem. Its sample count is the replayed corpus's, which the command
//! pins (none in the file).

use super::entry;
use crate::forms::{ListedEntry, Rung};

/// True for a path of cargo-fuzz's own layout.
pub fn is_fuzz_target_path(path: &str) -> bool {
    path.starts_with("fuzz/fuzz_targets/") || path.contains("/fuzz/fuzz_targets/")
}

pub fn list(path: &str, text: &str) -> Vec<ListedEntry> {
    let Some(at) = text.lines().position(|l| l.trim_start().starts_with("fuzz_target!(")) else { return Vec::new() };
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".rs");
    vec![entry(path, at, stem, text, Rung::Property)]
}
