//! The vector leg of the one search has two paths, the graph of the embedding space and the scan
//! of its vectors: the same rows in the same order either way.

use super::*;
use proptest::prelude::*;

/// An embedder whose vector is the numbers written in the text.
struct Written;
impl Embedder for Written {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        Some(text.split(' ').filter_map(|x| x.parse().ok()).collect())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
}
