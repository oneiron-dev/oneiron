// SPDX-License-Identifier: Apache-2.0
//! Compare every CPU logit with the scalar graph, including signed zero.

use super::{parse, tiny, FUSED, MIXED, SPLIT};
use neon_decode_qwen35_gguf::{
    forward, reference_forward, CpuCache, CpuPlan, ReferenceCache, PACKED_BYTES_AT_MOST,
};

fn ids(n: usize, seed: u32) -> Vec<u32> {
    (0..n as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 7) % tiny::VOCAB as u32)
        .collect()
}

pub(super) fn assert_bits(got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "{what}: logit {i}: {g} vs {w}");
    }
}

pub(super) fn all_layouts_match_scalar_through_block_and_plan_changes() {
    // File offsets are aligned relative to the input, whose base need not be.
    let mut buf = vec![0; SPLIT.len() + 3];
    let offset = (5 - (buf.as_ptr() as usize & 3)) & 3;
    let unaligned = &mut buf[offset..offset + SPLIT.len()];
    unaligned.copy_from_slice(&SPLIT);
    let (packed, expanded) = &*MIXED;
    let long = &[47, 1, 48, 1, 49, 1, 1, 97, 1];
    let reuse = &[48, 1, 1, 2, 48, 1, 17, 1, 1];
    for (data, blocks, seed, name) in [
        (
            SPLIT.as_slice(),
            &[1, 1, 2, 3, 5, 6, 7, 1, 12, 1, 1][..],
            77,
            "split",
        ),
        (&FUSED, &[4, 1, 13, 1, 1], 77, "fused"),
        (unaligned, &[3, 1, 1], 77, "unaligned"),
        (packed, &[9, 1, 1, 6], 77, "mixed"),
        (expanded, &[9, 1, 1, 6], 77, "expanded"),
        (&SPLIT, long, 77, "long"),
        (&SPLIT, reuse, 31, "reuse"),
    ] {
        let model = parse(data);
        let plan = CpuPlan::new(&model, data).unwrap();
        let mut reference = ReferenceCache::default();
        let mut caches: [CpuCache; 3] = Default::default();
        let all = ids(blocks.iter().sum(), seed);
        let mut rest = all.as_slice();
        for (step, &n) in blocks.iter().enumerate() {
            let (tokens, remaining) = rest.split_at(n);
            rest = remaining;
            let want = reference_forward(&model, data, &mut reference, tokens).unwrap();
            for (cache, packed) in caches.iter_mut().zip([true, false, step % 2 == 0]) {
                let got = if packed {
                    plan.forward(data, cache, tokens)
                } else {
                    forward(&model, data, cache, tokens)
                };
                assert_bits(
                    &got.unwrap(),
                    &want,
                    &format!("{name} {step} packed={packed}"),
                );
            }
        }
    }
}

pub(super) fn packed_bytes_at_most_bound_and_bit_identity() {
    assert_eq!(PACKED_BYTES_AT_MOST, 64 * 1024 * 1024);
    let model = parse(&SPLIT);
    let default = CpuPlan::new(&model, &SPLIT).unwrap();
    let needed = default.total_matrix_packed_bytes();
    assert!(needed > 0 && needed < PACKED_BYTES_AT_MOST);
    let limited = |n| CpuPlan::with_packed_bytes_at_most(&model, &SPLIT, n).unwrap();
    let mut reference = ReferenceCache::default();
    let steps = [ids(53, 19), ids(1, 23)].map(|tokens| {
        let want = reference_forward(&model, &SPLIT, &mut reference, &tokens).unwrap();
        (tokens, want)
    });
    for (plan, packed) in [
        (default, true),
        (limited(0), false),
        (limited(needed - 1), false),
        (limited(needed), true),
    ] {
        assert_eq!(plan.total_matrix_packed_bytes(), needed);
        assert_eq!(plan.packed_bytes_needed(), needed);
        assert_eq!(plan.packed_bytes(), if packed { needed } else { 0 });
        assert_eq!(plan.cpu_packed(), packed);
        let mut cache = CpuCache::default();
        for (tokens, want) in &steps {
            let row = plan.forward(&SPLIT, &mut cache, tokens).unwrap();
            assert_bits(&row, want, "pack limit");
        }
    }
}

pub(super) fn branches_refusals_and_reset_preserve_reference_bits() {
    let model = parse(&SPLIT);
    let plan = CpuPlan::new(&model, &SPLIT).unwrap();
    let run = |cache: &mut CpuCache, ids: &[u32]| plan.forward(&SPLIT, cache, ids).unwrap();
    let invalid = [tiny::VOCAB as u32];
    let mut cache = CpuCache::default();
    for bad in [
        &[][..],
        &invalid,
        &[0, u32::MAX],
        &ids(tiny::CONTEXT + 1, 0),
    ] {
        assert!(plan.forward(&SPLIT, &mut cache, bad).is_err());
        assert!(forward(&model, &SPLIT, &mut cache, bad).is_err());
    }
    run(&mut cache, &ids(tiny::CONTEXT, 0));
    assert!(plan.forward(&SPLIT, &mut cache, &[1]).is_err());

    let mut suffix = tiny::byte_ids(b" world");
    suffix.extend([tiny::IM_END_ID, tiny::byte_id(b'!')]);
    for (prompt, warm, more) in [
        (tiny::byte_ids(b"hello"), 0, suffix),
        (ids(40, 1), 0, ids(3, 2)),
        (ids(41, 7), 3, ids(9, 9)),
    ] {
        let mut reference = ReferenceCache::default();
        let mut oracle =
            |tokens: &[u32]| reference_forward(&model, &SPLIT, &mut reference, tokens).unwrap();
        let mut cache = CpuCache::default();
        let original = oracle(&prompt);
        assert_bits(&run(&mut cache, &prompt), &original, "prompt");
        let step = ids(1, 8);
        let mut history = prompt.clone();
        for _ in 0..warm {
            history.extend_from_slice(&step);
            assert_bits(&run(&mut cache, &step), &oracle(&step), "decode");
        }
        let mut branch = cache.clone();
        let mut stream = cache.clone();
        let mut fresh = Vec::new();
        for token in more.chunks(1) {
            history.extend_from_slice(token);
            let row = forward(&model, &SPLIT, &mut stream, token).unwrap();
            fresh = forward(&model, &SPLIT, &mut CpuCache::default(), &history).unwrap();
            super::assert_close_tol(&row, &fresh, 1e-4, "stepped clone");
        }
        let want = oracle(&more);
        let unpacked = forward(&model, &SPLIT, &mut cache.clone(), &more).unwrap();
        assert_bits(&unpacked, &want, "unpacked clone");
        super::assert_close_tol(&unpacked, &fresh, 1e-4, "clone continuation");
        run(&mut branch.clone(), &ids(9, 3));
        assert_bits(&run(&mut branch, &more), &want, "clone regrows scratch");
        assert_bits(&run(&mut cache, &more), &want, "original");
        for bad in [&[][..], &invalid] {
            assert!(plan.forward(&SPLIT, &mut cache, bad).is_err());
        }
        assert_bits(&run(&mut cache, &step), &oracle(&step), "after refusal");
        cache = CpuCache::default();
        assert_bits(&run(&mut cache, &prompt), &original, "after reset");
    }
}
