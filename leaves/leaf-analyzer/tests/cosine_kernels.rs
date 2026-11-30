// COPIED FROM crates/oneiron-retrieval/tests/widened_seams.rs @ fc850abbb26 (the cosine test; the file's other test is score fusion's and is not here)
//! The cosine kernels refuse bad input when called from outside the crate exactly as they did inside it.

use leaf_analyzer::distance::{PreparedCosine, cosine_distance, cosine_similarity};

#[test]
fn cosine_kernels_refuse_mismatched_lengths_before_any_vector_read() {
    // Nine lanes reach past one SIMD block, so a missing length check would read out of bounds.
    let query = [1.0_f32; 9];
    let short = [1.0_f32; 8];
    assert_eq!(cosine_similarity(&query, &short), 0.0);
    assert_eq!(cosine_distance(&query, &short), 1.0);
    let prepared = PreparedCosine::new(&query);
    assert_eq!(prepared.distance(&short), 1.0);
    assert_eq!(prepared.distance(&[]), 1.0);
    assert!(prepared.distance(&query).abs() < 1e-6);
}
