// SPDX-License-Identifier: Apache-2.0
//! The CPU engine against the scalar reference: every logit, bit for bit.

#[allow(dead_code)]
#[path = "support/tiny.rs"]
mod tiny;

use neon_decode_qwen35_gguf::{
    forward, reference_forward, CpuCache, CpuPlan, Model, ReferenceCache, PACKED_BYTES_AT_MOST,
};

fn ids(n: usize, seed: u32) -> Vec<u32> {
    (0..n as u32).map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 7) % tiny::VOCAB as u32).collect()
}

fn assert_bits(got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "{what}: logit {i}: {g} vs {w}");
    }
}

/// The same tokens in blocks of the given sizes: packed plan, unpacked calls
/// and the reference, compared after every block.
fn compare(data: &[u8], blocks: &[usize], what: &str) {
    let model = Model::parse(data).unwrap();
    let plan = CpuPlan::new(&model, data).unwrap();
    let (mut packed, mut unpacked, mut reference) = (CpuCache::default(), CpuCache::default(), ReferenceCache::default());
    let all = ids(blocks.iter().sum(), 77);
    let mut at = 0;
    for &n in blocks {
        let block = &all[at..at + n];
        at += n;
        let want = reference_forward(&model, data, &mut reference, block).unwrap();
        assert_bits(&plan.forward(data, &mut packed, block).unwrap(), &want, &format!("{what} packed at {at}"));
        assert_bits(&forward(&model, data, &mut unpacked, block).unwrap(), &want, &format!("{what} unpacked at {at}"));
    }
}

#[test]
fn split_and_fused_tensors() {
    compare(&tiny::tiny(), &[1, 1, 2, 3, 5, 6, 7, 1, 12, 1, 1], "split");
    compare(&tiny::tiny_fused(), &[4, 1, 13, 1, 1], "fused");
}

#[test]
fn every_quantised_kind() {
    let (a, b) = tiny::mixed();
    compare(&a, &[9, 1, 1, 6], "mixed a");
    compare(&b, &[9, 1, 1, 6], "mixed b");
}

#[test]
fn prompts_longer_than_a_block_and_branches() {
    let data = tiny::tiny();
    compare(&data, &[47, 1, 48, 1, 49, 1, 1, 97, 1], "long");
    // A cloned cache continues exactly like the original.
    let model = Model::parse(&data).unwrap();
    let plan = CpuPlan::new(&model, &data).unwrap();
    let mut cache = CpuCache::default();
    plan.forward(&data, &mut cache, &ids(40, 1)).unwrap();
    let mut branch = cache.clone();
    let a = plan.forward(&data, &mut cache, &ids(3, 2)).unwrap();
    plan.forward(&data, &mut branch.clone(), &ids(9, 3)).unwrap();
    assert_bits(&plan.forward(&data, &mut branch, &ids(3, 2)).unwrap(), &a, "branch");
}

#[test]
fn refusals() {
    let data = tiny::tiny();
    let model = Model::parse(&data).unwrap();
    let plan = CpuPlan::new(&model, &data).unwrap();
    let mut cache = CpuCache::default();
    assert!(plan.forward(&data, &mut cache, &[]).is_err());
    assert!(plan.forward(&data, &mut cache, &[tiny::VOCAB as u32]).is_err());
    assert!(plan.forward(&data, &mut cache, &ids(tiny::CONTEXT + 1, 0)).is_err());
    plan.forward(&data, &mut cache, &ids(tiny::CONTEXT, 0)).unwrap();
    assert!(plan.forward(&data, &mut cache, &[1]).is_err());
}

#[test]
fn packed_bytes_at_most_bound_and_bit_identity() {
    assert_eq!(PACKED_BYTES_AT_MOST, 64 * 1024 * 1024);
    let data = tiny::tiny();
    let model = Model::parse(&data).unwrap();

    // Default 64 MiB packs tiny (~7 MiB).
    let default_plan = CpuPlan::new(&model, &data).unwrap();
    let exact_bytes = default_plan.total_matrix_packed_bytes();
    assert!(exact_bytes > 0 && exact_bytes < PACKED_BYTES_AT_MOST);
    assert_eq!(default_plan.packed_bytes(), exact_bytes);
    assert_eq!(default_plan.packed_bytes_needed(), exact_bytes);
    assert!(default_plan.cpu_packed());

    // 0 disables packing cleanly.
    let disabled_plan = CpuPlan::with_packed_bytes_at_most(&model, &data, 0).unwrap();
    assert_eq!(disabled_plan.packed_bytes(), 0);
    assert_eq!(disabled_plan.total_matrix_packed_bytes(), exact_bytes);
    assert_eq!(disabled_plan.packed_bytes_needed(), exact_bytes);
    assert!(!disabled_plan.cpu_packed());

    // Exact boundary: bytes - 1 stays unpacked; exact bytes packs. The bytes
    // needed do not depend on the limit.
    let below_plan = CpuPlan::with_packed_bytes_at_most(&model, &data, exact_bytes - 1).unwrap();
    assert_eq!(below_plan.packed_bytes(), 0);
    assert_eq!(below_plan.packed_bytes_needed(), exact_bytes);
    assert!(below_plan.packed_bytes_needed() > exact_bytes - 1);
    assert!(!below_plan.cpu_packed());
    let exact_plan = CpuPlan::with_packed_bytes_at_most(&model, &data, exact_bytes).unwrap();
    assert_eq!(exact_plan.packed_bytes(), exact_bytes);
    assert_eq!(exact_plan.packed_bytes_needed(), exact_bytes);
    assert!(exact_plan.cpu_packed());
    for plan in [&default_plan, &disabled_plan, &below_plan, &exact_plan] {
        assert_eq!(plan.cpu_packed(), plan.packed_bytes() > 0);
        assert_eq!(plan.packed_bytes_needed(), plan.total_matrix_packed_bytes());
    }

    // Every setting produces bit-identical F32 logits across prompt prefill + decode.
    let prompt = ids(53, 19);
    let step = ids(1, 23);
    let mut r_cache = ReferenceCache::default();
    let r_p = reference_forward(&model, &data, &mut r_cache, &prompt).unwrap();
    let r_s = reference_forward(&model, &data, &mut r_cache, &step).unwrap();
    for (label, plan) in [
        ("default", &default_plan),
        ("disabled-0", &disabled_plan),
        ("below-1", &below_plan),
        ("exact", &exact_plan),
    ] {
        let mut cache = CpuCache::default();
        assert_bits(&plan.forward(&data, &mut cache, &prompt).unwrap(), &r_p, &format!("{label} prefill"));
        assert_bits(&plan.forward(&data, &mut cache, &step).unwrap(), &r_s, &format!("{label} decode"));
    }
}
