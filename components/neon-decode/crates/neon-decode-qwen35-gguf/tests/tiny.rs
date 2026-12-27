// SPDX-License-Identifier: Apache-2.0
//! Integration tests over the synthetic tiny qwen35 GGUF fixture
//! (`support/tiny.rs`): parsing, tokenizer tables, CPU full-model
//! forward in split and fused tensor forms, batch (prefill) versus
//! token-by-token decoding through the incremental cache, exact
//! GGML dequantisation for every supported kind, and (on macOS) a
//! Metal parity check against the CPU reference.
//!
//! Form-equivalence tests compare variants built from identical
//! logical weights, so any disagreement is a layout bug in the
//! engine (interleaved query/gate rows, fused-row order, cache
//! handling), not weight noise. Tolerances are loose enough for
//! different summation orders but far below the O(1) differences a
//! layout permutation would produce.

#[allow(dead_code)]
#[path = "support/tiny.rs"]
mod tiny;

use neon_decode_qwen35_gguf::{dequant, f16_to_f32, f32_to_f16, forward, row_bytes, CpuCache, Model};
use tiny::{byte_id, byte_ids, Opts};

const TOL: f32 = 1e-4;

fn parse(data: &[u8]) -> Model {
    Model::parse(data).expect("tiny fixture must parse")
}

fn run(data: &[u8], ids: &[u32]) -> Vec<f32> {
    let model = parse(data);
    let mut cache = CpuCache::default();
    forward(&model, data, &mut cache, ids).expect("forward must succeed")
}

/// Feed `ids` in one batch through a fresh cache.
fn batch(data: &[u8], ids: &[u32]) -> Vec<f32> {
    run(data, ids)
}

/// Feed `ids` one token at a time through a fresh cache; returns the
/// logits after every prefix, in order.
fn stepped(data: &[u8], ids: &[u32]) -> Vec<Vec<f32>> {
    let model = parse(data);
    let mut cache = CpuCache::default();
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        out.push(forward(&model, data, &mut cache, &[id]).expect("step must succeed"));
    }
    out
}

fn assert_close(a: &[f32], b: &[f32], ctx: &str) {
    assert_close_tol(a, b, TOL, ctx);
}

fn assert_close_tol(a: &[f32], b: &[f32], tol: f32, ctx: &str) {
    assert_eq!(a.len(), b.len(), "{ctx}: logit count");
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        assert!(x.is_finite(), "{ctx}: logit {i} not finite ({x})");
        let diff = (x - y).abs();
        assert!(
            diff <= tol * (1.0 + y.abs()),
            "{ctx}: logit {i} differs: {x} vs {y} (diff {diff})"
        );
    }
}

fn assert_finite_nontrivial(logits: &[f32], ctx: &str) {
    assert_eq!(logits.len(), tiny::VOCAB, "{ctx}: vocab-sized logits");
    assert!(logits.iter().all(|v| v.is_finite()), "{ctx}: all finite");
    assert!(logits.iter().any(|v| *v != 0.0), "{ctx}: not all zero");
    let mean = logits.iter().sum::<f32>() / logits.len() as f32;
    let var = logits.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / logits.len() as f32;
    assert!(var > 1e-3, "{ctx}: logits must vary across vocab (var {var})");
}

fn seqs() -> Vec<Vec<u32>> {
    vec![
        vec![byte_id(b'A')],
        byte_ids(b"hello"),
        byte_ids(b"hello world"),
        vec![tiny::IM_START_ID as u32, byte_id(b'u'), byte_id(b's'), byte_id(b'e'), byte_id(b'r'), tiny::IM_END_ID as u32],
        // Deterministic pseudo-random ids spanning the whole vocab,
        // including specials and EOS as ordinary embedding lookups.
        (0..17u32).map(|i| (i * 37 + 11) % tiny::VOCAB as u32).collect(),
    ]
}

#[test]
fn parses_tiny_metadata_vocab_and_tensors() {
    let data = tiny::tiny();
    let m = parse(&data);
    let hp = &m.hp;
    assert_eq!(hp.layers, tiny::LAYERS);
    assert_eq!(hp.embd, tiny::EMBD);
    assert_eq!(hp.ff, tiny::FF);
    assert_eq!(hp.heads, tiny::HEADS);
    assert_eq!(hp.kv_heads, tiny::KV_HEADS);
    assert_eq!(hp.head_dim, tiny::HEAD_DIM);
    assert_eq!(hp.value_dim, tiny::VALUE_DIM);
    assert_eq!(hp.interval, tiny::INTERVAL);
    assert_eq!(hp.rope_dim, tiny::ROPE_DIM);
    assert_eq!(hp.conv, tiny::CONV);
    assert_eq!(hp.inner, tiny::INNER);
    assert_eq!(hp.state, tiny::STATE);
    assert_eq!(hp.rank, tiny::RANK);
    assert_eq!(hp.groups, tiny::GROUPS);
    assert_eq!(hp.vocab, tiny::VOCAB);
    assert_eq!(hp.context, tiny::CONTEXT);
    assert_eq!(hp.sections, tiny::SECTIONS);
    assert_eq!(hp.eps, tiny::EPS);
    assert_eq!(hp.freq_base, tiny::FREQ_BASE);
    // Layers 0..=2 recurrent (GDN), layer 3 full attention.
    let rec: Vec<bool> = (0..hp.layers).map(|i| hp.recurrent(i)).collect();
    assert_eq!(rec, vec![true, true, true, false]);

    // Tokenizer tables.
    assert_eq!(m.tokens.len(), tiny::VOCAB);
    assert_eq!(m.tokens[tiny::EOS_ID as usize], "<|endoftext|>");
    assert_eq!(m.tokens[tiny::IM_START_ID as usize], "<|im_start|>");
    assert_eq!(m.tokens[tiny::IM_END_ID as usize], "<|im_end|>");
    for b in 0..=255u8 {
        assert_eq!(
            m.tokens[tiny::BYTE_OFFSET + b as usize],
            tiny::byte_token(b),
            "byte token for {b}"
        );
        assert_eq!(m.token_types[tiny::BYTE_OFFSET + b as usize], 6);
    }
    assert_eq!(&m.token_types[..tiny::BYTE_OFFSET], &[3, 3, 3, 3]);
    assert_eq!(m.token_types.len(), tiny::VOCAB);
    assert!(m.merges.is_empty(), "merge-free fixture");
    assert_eq!(m.eos, Some(tiny::EOS_ID));
    assert_eq!(m.template, tiny::TEMPLATE);

    // GPT-2 byte-encoder spot checks (known mappings).
    assert_eq!(tiny::byte_char(b'A'), 'A');
    assert_eq!(tiny::byte_char(b' '), '\u{0120}'); // Ġ
    assert_eq!(tiny::byte_char(b'\n'), '\u{010A}'); // Ċ
    assert_eq!(tiny::byte_char(0), '\u{0100}'); // Ā
    assert_eq!(tiny::byte_char(255), 'ÿ');
    assert_eq!(tiny::byte_char(161), '¡');
    assert_eq!(tiny::byte_char(127), '\u{0121}'); // ġ
    // All 256 byte chars are distinct single characters.
    let mut seen = std::collections::HashSet::new();
    for b in 0..=255u8 {
        assert!(seen.insert(tiny::byte_char(b)), "byte char collision at {b}");
    }

    // Split-form tensor layout of the default fixture.
    let t = &m.tensors;
    assert_eq!(t["token_embd.weight"].dims, [tiny::EMBD, tiny::VOCAB]);
    assert_eq!(t["token_embd.weight"].kind, 1, "token_embd is F16");
    assert_eq!(t["output_norm.weight"].dims, [tiny::EMBD]);
    assert_eq!(t["output.weight"].dims, [tiny::EMBD, tiny::VOCAB]);
    for i in 0..3 {
        let p = format!("blk.{i}");
        assert_eq!(t[&format!("{p}.attn_norm.weight")].dims, [tiny::EMBD]);
        assert_eq!(t[&format!("{p}.post_attention_norm.weight")].dims, [tiny::EMBD]);
        assert_eq!(t[&format!("{p}.attn_qkv.weight")].dims, [tiny::EMBD, tiny::CONV_DIM]);
        assert_eq!(t[&format!("{p}.attn_gate.weight")].dims, [tiny::EMBD, tiny::INNER]);
        assert_eq!(t[&format!("{p}.ssm_conv1d.weight")].dims, [tiny::CONV, tiny::CONV_DIM]);
        assert_eq!(t[&format!("{p}.ssm_dt.bias")].dims, [tiny::RANK]);
        assert_eq!(t[&format!("{p}.ssm_a")].dims, [tiny::RANK]);
        assert_eq!(t[&format!("{p}.ssm_beta.weight")].dims, [tiny::EMBD, tiny::RANK]);
        assert_eq!(t[&format!("{p}.ssm_alpha.weight")].dims, [tiny::EMBD, tiny::RANK]);
        assert_eq!(t[&format!("{p}.ssm_norm.weight")].dims, [tiny::STATE]);
        assert_eq!(t[&format!("{p}.ssm_out.weight")].dims, [tiny::INNER, tiny::EMBD]);
        assert_eq!(t[&format!("{p}.ffn_gate.weight")].dims, [tiny::EMBD, tiny::FF]);
        assert_eq!(t[&format!("{p}.ffn_down.weight")].dims, [tiny::FF, tiny::EMBD]);
    }
    // Full-attention layer: query+gate fused per head inside attn_q.
    assert_eq!(t["blk.3.attn_q.weight"].dims, [tiny::EMBD, 2 * tiny::Q_DIM]);
    assert_eq!(t["blk.3.attn_k.weight"].dims, [tiny::EMBD, tiny::KV_DIM]);
    assert_eq!(t["blk.3.attn_v.weight"].dims, [tiny::EMBD, tiny::KV_DIM]);
    assert_eq!(t["blk.3.attn_output.weight"].dims, [tiny::Q_DIM, tiny::EMBD]);
    assert_eq!(t["blk.3.attn_q_norm.weight"].dims, [tiny::HEAD_DIM]);
    assert_eq!(t["blk.3.attn_k_norm.weight"].dims, [tiny::HEAD_DIM]);
    assert!(!t.contains_key("blk.3.attn_gate.weight"));
}

#[test]
fn tiny_logits_are_finite_nontrivial_and_input_dependent() {
    let data = tiny::tiny();
    let mut outputs: Vec<Vec<f32>> = Vec::new();
    for ids in seqs() {
        let logits = batch(&data, &ids);
        assert_finite_nontrivial(&logits, "tiny");
        // Deterministic: a fresh run is bit-identical.
        assert_eq!(batch(&data, &ids), logits);
        outputs.push(logits);
    }
    // Different inputs must give materially different logits.
    for w in outputs.windows(2) {
        let maxdiff = w[0]
            .iter()
            .zip(&w[1])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(maxdiff > 1e-2, "distinct inputs must differ (maxdiff {maxdiff})");
    }
}

/// Independent NumPy graph (out/audit/tiny_golden.py): no shared layer
/// code or dequantizer. Check a few non-adjacent prefixes, not just the
/// self-consistency of split and concatenated projections.
#[test]
fn known_tiny_logits() {
    let data = tiny::tiny();
    let seq = stepped(&data, &byte_ids(b"hello world"));
    for (n, winner, sample) in [
        (2usize, 101usize, [1.7844014f32, -0.2326263, -1.4506087, -0.717531]),
        (5, 20, [1.459895, 0.318337, 0.6080952, -0.9758492]),
        (11, 251, [1.4745556, 0.2792836, 0.5383829, 0.3289723]),
    ] {
        let logits = &seq[n-1];
        assert!(logits.iter().all(|&v| v <= logits[winner]));
        assert_close_tol(&[logits[winner], logits[0], logits[100], logits[259]],
                         &sample, 0.003, "NumPy graph");
    }
}

#[test]
fn split_vs_fused_gdn_forms_match() {
    let base = tiny::tiny();
    let variants: Vec<(&str, Vec<u8>)> = vec![
        (
            "fused_gdn_qkvz",
            tiny::tiny_with(Opts { fused_gdn_qkvz: true, ..Opts::default() }),
        ),
        (
            "fused_beta_alpha",
            tiny::tiny_with(Opts { fused_beta_alpha: true, ..Opts::default() }),
        ),
        (
            "fused_beta_alpha_cat",
            tiny::tiny_with(Opts {
                fused_beta_alpha: true,
                beta_alpha_cat: true,
                ..Opts::default()
            }),
        ),
        ("tiny_fused()", tiny::tiny_fused()),
    ];
    for ids in seqs() {
        let want = batch(&base, &ids);
        for (name, data) in &variants {
            let got = batch(data, &ids);
            assert_close(&got, &want, &format!("{name} vs split"));
        }
    }
    // Fused tensor names are really the ones emitted (and split gone).
    let fused = parse(&tiny::tiny_fused());
    assert!(fused.tensors.contains_key("blk.0.attn_qkv_gate.weight"));
    assert!(!fused.tensors.contains_key("blk.0.attn_qkv.weight"));
    assert!(fused.tensors.contains_key("blk.0.ssm_beta_alpha_cat.weight"));
    assert!(!fused.tensors.contains_key("blk.0.ssm_beta.weight"));
    assert_eq!(
        fused.tensors["blk.0.attn_qkv_gate.weight"].dims,
        [tiny::EMBD, tiny::CONV_DIM + tiny::INNER]
    );
    assert_eq!(
        fused.tensors["blk.0.ssm_beta_alpha_cat.weight"].dims,
        [tiny::EMBD, 2 * tiny::RANK]
    );
    let fused2 = parse(&tiny::tiny_with(Opts {
        fused_beta_alpha: true,
        ..Opts::default()
    }));
    assert!(fused2.tensors.contains_key("blk.0.ssm_beta_alpha.weight"));
    assert!(!fused2.tensors.contains_key("blk.0.ssm_beta_alpha_cat.weight"));
}

#[test]
fn full_attn_gate_split_and_fused_qkv_match() {
    let base = tiny::tiny();
    let gate_split = tiny::tiny_with(Opts { attn_gate_split: true, ..Opts::default() });
    let fused_qkv = tiny::tiny_with(Opts { fused_attn_qkv: true, ..Opts::default() });
    let m = parse(&gate_split);
    assert_eq!(m.tensors["blk.3.attn_q.weight"].dims, [tiny::EMBD, tiny::Q_DIM]);
    assert_eq!(m.tensors["blk.3.attn_gate.weight"].dims, [tiny::EMBD, tiny::Q_DIM]);
    let m = parse(&fused_qkv);
    assert!(!m.tensors.contains_key("blk.3.attn_q.weight"));
    assert_eq!(
        m.tensors["blk.3.attn_qkv.weight"].dims,
        [tiny::EMBD, 2 * tiny::Q_DIM + 2 * tiny::KV_DIM]
    );
    for ids in seqs() {
        let want = batch(&base, &ids);
        assert_close(&batch(&gate_split, &ids), &want, "attn gate split vs fused-in-q");
        assert_close(&batch(&fused_qkv, &ids), &want, "attn_qkv fused vs split q/k/v");
    }
}

#[test]
fn tied_output_head_runs_and_differs_from_separate_head() {
    let tied = tiny::tiny_with(Opts { tied_output: true, ..Opts::default() });
    let m = parse(&tied);
    assert!(!m.tensors.contains_key("output.weight"));
    for ids in seqs() {
        let logits = batch(&tied, &ids);
        assert_finite_nontrivial(&logits, "tied output");
        // The separate random output head of `tiny()` must not
        // accidentally coincide with the tied embedding head.
        let separate = batch(&tiny::tiny(), &ids);
        let maxdiff = logits
            .iter()
            .zip(&separate)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(maxdiff > 1e-2, "tied vs separate head differ ({maxdiff})");
    }
}

#[test]
fn q8_beta_alpha_full_model_runs_and_matches_across_forms() {
    let split = tiny::tiny_with(Opts { q8_beta_alpha: true, ..Opts::default() });
    let fused = tiny::tiny_with(Opts {
        q8_beta_alpha: true,
        fused_beta_alpha: true,
        fused_gdn_qkvz: true,
        ..Opts::default()
    });
    let m = parse(&split);
    assert_eq!(m.tensors["blk.0.ssm_beta.weight"].kind, 8, "Q8_0");
    assert_eq!(m.tensors["blk.0.ssm_alpha.weight"].kind, 8, "Q8_0");
    for ids in seqs() {
        let want = batch(&split, &ids);
        assert_finite_nontrivial(&want, "q8 beta/alpha");
        assert_close(&batch(&fused, &ids), &want, "q8 fused vs split");
        // And batch == stepped on the quantised file too.
        assert_close(&stepped(&split, &ids).last().unwrap(), &want, "q8 stepped vs batch");
    }
}

#[test]
fn batch_equals_token_by_token_and_prefixes_agree() {
    for data in [tiny::tiny(), tiny::tiny_fused()] {
        for ids in seqs() {
            let whole = batch(&data, &ids);
            let steps = stepped(&data, &ids);
            assert_eq!(steps.len(), ids.len());
            // Every prefix: batch-of-prefix equals stepped state.
            for k in 1..=ids.len() {
                let prefix = batch(&data, &ids[..k]);
                assert_close(&prefix, &steps[k - 1], &format!("prefix {k} of {}", ids.len()));
            }
            assert_close(&steps.last().unwrap(), &whole, "stepped final vs batch");
        }
    }
}

#[test]
fn cache_clone_branches_and_continuation_match_fresh_runs() {
    let data = tiny::tiny();
    let model = parse(&data);
    let mut ids = byte_ids(b"hello world");
    ids.extend_from_slice(&[tiny::IM_END_ID as u32, byte_id(b'!')]);
    let split_at = 5;

    // Batch prefix, clone the cache, continue both halves on clones.
    let mut cache = CpuCache::default();
    forward(&model, &data, &mut cache, &ids[..split_at]).unwrap();
    let mut branch_a = cache.clone();
    let mut branch_b = cache.clone();
    let a = forward(&model, &data, &mut branch_a, &ids[split_at..]).unwrap();
    let b = forward(&model, &data, &mut branch_b, &ids[split_at..]).unwrap();
    assert_eq!(a, b, "cloned caches continue identically");
    assert_close(&a, &batch(&data, &ids), "prefix+continuation vs whole batch");

    // Branching must not disturb the original cache.
    let c = forward(&model, &data, &mut cache, &ids[split_at..]).unwrap();
    assert_close(&c, &a, "original cache after cloning");

    // Stepped continuation after a batch prefix equals the whole run.
    let mut cache = CpuCache::default();
    forward(&model, &data, &mut cache, &ids[..split_at]).unwrap();
    let mut last = Vec::new();
    for &id in &ids[split_at..] {
        last = forward(&model, &data, &mut cache, &[id]).unwrap();
    }
    assert_close(&last, &batch(&data, &ids), "batch prefix + stepped rest");
}

#[test]
fn packed_mixed_weights_match_expanded_f32() {
    let (packed, expanded) = tiny::mixed();
    let model = parse(&packed);
    for kind in [0, 1, 8, 12, 13, 14, 30] {
        assert!(model.tensors.values().any(|t| t.kind == kind));
    }
    let ids = byte_ids(b"abcde");
    let expected = batch(&expanded, &ids);
    assert_finite_nontrivial(&expected, "expanded");
    assert_eq!(batch(&packed, &ids), expected);
    assert_eq!(stepped(&packed, &ids).last().unwrap(), &expected);
    #[cfg(target_os = "macos")]
    {
        use neon_decode_qwen35_gguf::metal::{forward, Device, MetalCache};
        let device = Device::new(&model, &packed).unwrap();
        let got = forward(&device, &mut MetalCache::default(), &ids).unwrap();
        assert_close_tol(&got, &expected, 0.05, "packed Metal GEMM");
        let mut cache = MetalCache::default();
        for (i, id) in ids.iter().enumerate() {
            let got = forward(&device, &mut cache, &[*id]).unwrap();
            assert_close_tol(&got, &batch(&expanded, &ids[..=i]), 0.02, "packed Metal matvec");
        }
    }
}

#[test]
fn forward_rejects_out_of_vocab_ids() {
    let data = tiny::tiny();
    let model = parse(&data);
    let mut cache = CpuCache::default();
    assert!(forward(&model, &data, &mut cache, &[tiny::VOCAB as u32]).is_err());
    assert!(forward(&model, &data, &mut cache, &[0, u32::MAX]).is_err());
}

#[test]
fn parse_rejects_truncation_bad_magic_and_wrong_arch() {
    let data = tiny::tiny();
    assert!(Model::parse(&data[..data.len() / 2]).is_err(), "truncated");
    let mut bad = data.clone();
    bad[0] = b'X';
    assert!(Model::parse(&bad).is_err(), "bad magic");
    // First "qwen35" string value is general.architecture.
    let mut bad = data.clone();
    let at = bad.windows(6).position(|w| w == b"qwen35").expect("arch string present");
    bad[at + 5] = b'6';
    assert!(Model::parse(&bad).is_err(), "wrong architecture");
}

// ---------------------------------------------------------------------
// Exact dequantisation. Blocks are hand-built byte by byte from the
// GGML layouts; expected values are recomputed here from the layout
// definitions, with scales/mins/codes chosen to exercise every field
// (including 6-bit scale packing above 15 and both nibbles).
// ---------------------------------------------------------------------

fn pack_k_scales(scales: &[u8; 8], mins: &[u8; 8]) -> [u8; 12] {
    let mut b = [0u8; 12];
    for j in 0..4 {
        b[j] = (scales[j] & 0x3F) | (((scales[j + 4] >> 4) & 0x3) << 6);
        b[j + 4] = (mins[j] & 0x3F) | (((mins[j + 4] >> 4) & 0x3) << 6);
        b[j + 8] = (scales[j + 4] & 0x0F) | ((mins[j + 4] & 0x0F) << 4);
    }
    b
}

fn pattern(seed: u8, mul: u8, n: usize) -> Vec<u8> {
    (0..n).map(|i| seed.wrapping_add(mul.wrapping_mul(i as u8))).collect()
}

#[test]
fn row_bytes_and_length_validation() {
    assert_eq!(row_bytes(0, 3).unwrap(), 12); // F32
    assert_eq!(row_bytes(1, 3).unwrap(), 6); // F16
    assert_eq!(row_bytes(30, 3).unwrap(), 6); // BF16
    assert_eq!(row_bytes(8, 64).unwrap(), 68); // Q8_0
    assert_eq!(row_bytes(12, 256).unwrap(), 144); // Q4_K
    assert_eq!(row_bytes(12, 512).unwrap(), 288);
    assert_eq!(row_bytes(13, 256).unwrap(), 176); // Q5_K
    assert_eq!(row_bytes(14, 256).unwrap(), 210); // Q6_K
    assert!(row_bytes(12, 255).is_err());
    assert!(row_bytes(13, 128).is_err());
    assert!(row_bytes(14, 257).is_err());
    assert!(row_bytes(8, 31).is_err());
    assert!(row_bytes(2, 256).is_err(), "Q4_0 not supported");
    assert!(row_bytes(99, 256).is_err());

    // Length mismatch: error and dst untouched.
    let mut dst = vec![7.0f32; 256];
    assert!(dequant(12, &[0u8; 143], &mut dst).is_err());
    assert!(dst.iter().all(|v| *v == 7.0));
    assert!(dequant(0, &[0u8; 3], &mut vec![0.0; 8]).is_err());
    assert!(dequant(99, &[0u8; 8], &mut vec![0.0; 2]).is_err());
}

#[test]
fn f32_f16_bf16_dequant_exact() {
    // F32 passthrough.
    let vals: Vec<f32> = vec![0.0, -1.5, 3.25, 1e30, -0.0];
    let mut bytes = Vec::new();
    for v in &vals {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    let mut dst = vec![0.0; vals.len()];
    dequant(0, &bytes, &mut dst).unwrap();
    assert_eq!(dst, vals);

    // F16 known encodings.
    let cases: &[(u16, f32)] = &[
        (0x3C00, 1.0),
        (0xC000, -2.0),
        (0x0000, 0.0),
        (0x0001, 1.0 / 16777216.0),
        (0x03FF, 1023.0 / 16777216.0),
        (0x7C00, f32::INFINITY),
        (0xFC00, f32::NEG_INFINITY),
        (0x3555, 0.333251953125),
        (0x0400, 6.103515625e-5), // smallest normal 2^-14
    ];
    for &(h, want) in cases {
        assert_eq!(f16_to_f32(h), want, "{h:#06x}");
        let mut d = [0.0f32; 1];
        dequant(1, &h.to_le_bytes(), &mut d).unwrap();
        assert_eq!(d[0], want, "{h:#06x}");
    }
    assert_eq!(f16_to_f32(0x8000).to_bits(), 0x8000_0000);
    assert!(f16_to_f32(0x7E00).is_nan());

    // f32 -> f16: exact values, RNE ties, subnormals, overflow.
    assert_eq!(f32_to_f16(1.0), 0x3C00);
    assert_eq!(f32_to_f16(-2.0), 0xC000);
    assert_eq!(f32_to_f16(0.1), 0x2E66);
    assert_eq!(f32_to_f16(1.0 + 2f32.powi(-11)), 0x3C00, "tie to even down");
    assert_eq!(f32_to_f16(1.0 + 3.0 * 2f32.powi(-11)), 0x3C02, "tie to even up");
    assert_eq!(f32_to_f16(2f32.powi(-24)), 0x0001);
    assert_eq!(f32_to_f16(2f32.powi(-25)), 0x0000, "subnormal tie to even zero");
    assert_eq!(f32_to_f16(3.0 * 2f32.powi(-25)), 0x0002, "subnormal tie to even 2");
    assert_eq!(f32_to_f16(70000.0), 0x7C00, "overflow to inf");
    assert_eq!(f32_to_f16(f32::INFINITY), 0x7C00);
    assert_eq!(f32_to_f16(-0.0), 0x8000);
    // Round-trip is exact for exactly-representable values.
    for &v in &[0.5f32, -0.75, 3.140625, 6.103515625e-5, -1234.0] {
        assert_eq!(f16_to_f32(f32_to_f16(v)), v);
    }

    // BF16: high 16 bits of f32.
    let words: [u16; 4] = [0x3F80, 0xC000, 0x4049, 0x0000];
    let mut bytes = Vec::new();
    for w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    let mut dst = [0.0f32; 4];
    dequant(30, &bytes, &mut dst).unwrap();
    assert_eq!(dst, [1.0, -2.0, 3.140625, 0.0]);
}

#[test]
fn q8_0_dequant_exact() {
    // Two blocks: scales 0.5 (0x3800) and -0.25 (0xB400).
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0x3800u16.to_le_bytes());
    let codes1: Vec<i8> = (0..32).map(|i| i as i8 - 16).collect();
    for c in &codes1 {
        bytes.push(*c as u8);
    }
    bytes.extend_from_slice(&0xB400u16.to_le_bytes());
    let codes2: Vec<i8> = (0..32).map(|i| (31 - i as i8) * 4 - 60).collect();
    for c in &codes2 {
        bytes.push(*c as u8);
    }
    let mut dst = vec![0.0; 64];
    dequant(8, &bytes, &mut dst).unwrap();
    for i in 0..32 {
        assert_eq!(dst[i], 0.5 * codes1[i] as f32, "block0 {i}");
        assert_eq!(dst[32 + i], -0.25 * codes2[i] as f32, "block1 {i}");
    }
}

#[test]
fn q4_k_dequant_exact() {
    // d = 0.5, dmin = 0.25; scales/mins span the 6-bit packing.
    let scales: [u8; 8] = [0, 1, 17, 63, 32, 5, 48, 21];
    let mins: [u8; 8] = [2, 0, 9, 63, 16, 1, 40, 7];
    let qs = pattern(0x11, 37, 128);
    let mut block = Vec::with_capacity(144);
    block.extend_from_slice(&0x3800u16.to_le_bytes()); // d=0.5
    block.extend_from_slice(&0x3400u16.to_le_bytes()); // dmin=0.25
    block.extend_from_slice(&pack_k_scales(&scales, &mins));
    block.extend_from_slice(&qs);
    assert_eq!(block.len(), 144);
    let mut dst = vec![0.0; 256];
    dequant(12, &block, &mut dst).unwrap();
    for c in 0..4 {
        for l in 0..32 {
            let q = qs[c * 32 + l];
            let even = 0.5 * scales[2 * c] as f32 * (q & 0x0F) as f32 - 0.25 * mins[2 * c] as f32;
            let odd = 0.5 * scales[2 * c + 1] as f32 * (q >> 4) as f32 - 0.25 * mins[2 * c + 1] as f32;
            assert_eq!(dst[c * 64 + l], even, "chunk {c} even {l}");
            assert_eq!(dst[c * 64 + 32 + l], odd, "chunk {c} odd {l}");
        }
    }

    // Two back-to-back blocks with different d use the right stride:
    // block 1 is identical except d = 1.0 instead of 0.5, so its
    // values are block 0's plus the extra 0.5 * scale * code term.
    let mut block1 = block.clone();
    block1[0..2].copy_from_slice(&0x3C00u16.to_le_bytes());
    let mut both = block.clone();
    both.extend_from_slice(&block1);
    let mut dst2 = vec![0.0; 512];
    dequant(12, &both, &mut dst2).unwrap();
    assert_eq!(&dst2[..256], &dst[..]);
    for i in 0..256 {
        let c = i / 64;
        let l = (i % 64) % 32;
        let q = qs[c * 32 + l];
        let (s, code) = if i % 64 < 32 {
            (scales[2 * c], q & 0x0F)
        } else {
            (scales[2 * c + 1], q >> 4)
        };
        let want = dst[i] + 0.5 * s as f32 * code as f32;
        assert_eq!(dst2[256 + i], want, "block1 {i}");
    }
}

#[test]
fn q5_k_dequant_exact() {
    // d = 0.25 (0x3400), dmin = 0.5 (0x3800).
    let scales: [u8; 8] = [3, 0, 16, 63, 7, 33, 1, 25];
    let mins: [u8; 8] = [1, 4, 0, 12, 63, 2, 9, 5];
    let qh = pattern(0x07, 29, 32);
    let qs = pattern(0xA3, 53, 128);
    let mut block = Vec::with_capacity(176);
    block.extend_from_slice(&0x3400u16.to_le_bytes());
    block.extend_from_slice(&0x3800u16.to_le_bytes());
    block.extend_from_slice(&pack_k_scales(&scales, &mins));
    block.extend_from_slice(&qh);
    block.extend_from_slice(&qs);
    assert_eq!(block.len(), 176);
    let mut dst = vec![0.0; 256];
    dequant(13, &block, &mut dst).unwrap();
    for c in 0..4 {
        for l in 0..32 {
            let q = qs[c * 32 + l];
            let h = qh[l];
            let code0 = (q & 0x0F) as u32 + if h & (1 << (2 * c)) != 0 { 16 } else { 0 };
            let code1 = (q >> 4) as u32 + if h & (1 << (2 * c + 1)) != 0 { 16 } else { 0 };
            let even = 0.25 * scales[2 * c] as f32 * code0 as f32 - 0.5 * mins[2 * c] as f32;
            let odd = 0.25 * scales[2 * c + 1] as f32 * code1 as f32 - 0.5 * mins[2 * c + 1] as f32;
            assert_eq!(dst[c * 64 + l], even, "chunk {c} even {l}");
            assert_eq!(dst[c * 64 + 32 + l], odd, "chunk {c} odd {l}");
        }
    }
}

#[test]
fn q6_k_dequant_exact() {
    // d = 0.5 (0x3800); signed i8 sub-scales.
    let scales: [i8; 16] = [1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 13, -14, 15, -16];
    let ql = pattern(0x5A, 41, 128);
    let qh = pattern(0xC3, 67, 64);
    let mut block = Vec::with_capacity(210);
    block.extend_from_slice(&ql);
    block.extend_from_slice(&qh);
    for s in scales {
        block.push(s as u8);
    }
    block.extend_from_slice(&0x3800u16.to_le_bytes());
    assert_eq!(block.len(), 210);
    let mut dst = vec![0.0; 256];
    dequant(14, &block, &mut dst).unwrap();
    for half in 0..2 {
        let base = half * 128;
        let ql_h = &ql[half * 64..(half + 1) * 64];
        let qh_h = &qh[half * 32..(half + 1) * 32];
        let sc = &scales[half * 8..(half + 1) * 8];
        for l in 0..32 {
            let is = l / 16;
            let h = qh_h[l] as u32;
            let q1 = ((ql_h[l] & 0x0F) as u32) | ((h & 3) << 4);
            let q2 = ((ql_h[l + 32] & 0x0F) as u32) | (((h >> 2) & 3) << 4);
            let q3 = ((ql_h[l] >> 4) as u32) | (((h >> 4) & 3) << 4);
            let q4 = ((ql_h[l + 32] >> 4) as u32) | (((h >> 6) & 3) << 4);
            assert_eq!(dst[base + l], 0.5 * sc[is] as f32 * (q1 as f32 - 32.0), "h{half} l{l} q1");
            assert_eq!(dst[base + l + 32], 0.5 * sc[is + 2] as f32 * (q2 as f32 - 32.0), "h{half} l{l} q2");
            assert_eq!(dst[base + l + 64], 0.5 * sc[is + 4] as f32 * (q3 as f32 - 32.0), "h{half} l{l} q3");
            assert_eq!(dst[base + l + 96], 0.5 * sc[is + 6] as f32 * (q4 as f32 - 32.0), "h{half} l{l} q4");
        }
    }
}

// ---------------------------------------------------------------------
// Metal parity (Darwin only). Device creation must succeed on macOS
// (a missing device or initialisation error fails the test); the
// Metal forward must agree with the CPU reference within reduction-
// order tolerance, for both a batch and token-by-token feeding
// through its own cache.
// ---------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn metal_forward_matches_cpu() {
    use neon_decode_qwen35_gguf::metal::{forward as metal_forward, Device, MetalCache};
    let data = tiny::tiny();
    let model = parse(&data);
    let device = Device::new(&model, &data).expect("metal device must initialise on macOS");
    assert!(device.bytes() > 0, "device reports uploaded bytes");
    for ids in seqs() {
        let want = batch(&data, &ids);
        let mut cache = MetalCache::default();
        let got = metal_forward(&device, &mut cache, &ids).expect("metal forward");
        // Metal reduction order may differ from the F32 CPU path;
        // 2% relative still catches layout/state bugs (O(1) diffs).
        assert_close_tol(&got, &want, 2e-2, "metal batch vs cpu batch");
        // Token-by-token through a fresh Metal cache.
        let mut cache = MetalCache::default();
        let mut last = Vec::new();
        for &id in &ids {
            last = metal_forward(&device, &mut cache, &[id]).expect("metal step");
        }
        assert_close_tol(&last, &want, 2e-2, "metal stepped vs cpu batch");
    }
}

/// The startup parity check on this Mac, with its measured numbers. Run it
/// alone to time the check itself (other tests of this binary may have run
/// it first, and the result is cached per process):
/// `cargo test -p neon-decode-qwen35-gguf --test tiny metal_startup_check_passes_and_reports -- --exact --nocapture`
#[cfg(target_os = "macos")]
#[test]
fn metal_startup_check_passes_and_reports() {
    use neon_decode_qwen35_gguf::metal::{self, Device};
    use neon_decode_qwen35_gguf::startup_check::{self, BOUND, BOUND_QUANTISED_BATCH, CONTRACT};
    let started = std::time::Instant::now();
    let (info, check) = metal::startup_check().expect("the Metal device and library must be available on macOS");
    let elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
    println!(
        "metal startup check: device {:?}, Apple GPU family {}, passed {}, max_abs_diff {:.6e}, \
         max_scaled_diff {:.6e} (bound {:e}), max_scaled_diff_quantised_batch {:.6e} (bound {:e}; \
         under {:e} too: {}), argmax_mismatches {}, comparisons {}, incomplete {}, elapsed {:.1} ms, \
         contract {:?}, failure {:?}",
        info.name,
        info.apple_family,
        check.passed,
        check.max_abs_diff,
        check.max_scaled_diff,
        check.bound,
        check.max_scaled_diff_quantised_batch,
        check.bound_quantised_batch,
        check.bound,
        check.max_scaled_diff_quantised_batch <= check.bound,
        check.argmax_mismatches,
        check.comparisons,
        check.incomplete,
        elapsed_ms,
        check.contract,
        check.failure
    );
    assert!(!info.name.is_empty(), "the device reports its name");
    assert_eq!(check.contract, CONTRACT);
    assert_eq!(check.bound, BOUND);
    assert_eq!(check.bound_quantised_batch, BOUND_QUANTISED_BATCH);
    assert!(check.passed, "startup parity check failed: {:?}", check.failure);
    assert_eq!(check.failure, None);
    assert!(!check.incomplete);
    assert_eq!(check.argmax_mismatches, 0);
    let cases: usize = startup_check::fixtures().expect("fixtures").iter().map(|f| f.cases.len()).sum();
    assert_eq!(check.comparisons as usize, 2 * cases, "every case, batch and stepped");
    // A device admitted afterwards carries the same cached result.
    let data = tiny::tiny();
    let model = parse(&data);
    let device = Device::new(&model, &data).expect("metal device must initialise on macOS");
    assert_eq!(device.startup_check(), &check);
    assert_eq!(device.info(), &info);
}

include!("../../../tests/support/cases.rs");

cases!(
    engine_bits, "tiny/engine_bits.rs",
    split_and_fused_tensors,
    misaligned_gguf_matches_scalar,
    every_quantised_kind,
    prompts_longer_than_a_block_and_branches,
    refusals,
    packed_bytes_at_most_bound_and_bit_identity,
    reused_scratch_alternating_plans_and_block_sizes,
    reused_scratch_clone_reset_and_errors_match_reference,
);

cases!(
    metal_error_text, "tiny/metal_error_text.rs",
    no_error_string_interpolates_a_path,
    searched_paths_reach_only_the_search_and_stderr,
    the_library_errors_name_no_path,
    bridge_uses_no_filesystem_api,
    call_spans_skip_literals_and_comments,
);

cases!(
    metal_tuning_env, "tiny/metal_tuning_env.rs",
    every_environment_read_lies_in_the_tuning_branch,
    exactly_the_seven_names_occur,
    release_branch_compiles_in_the_unset_defaults,
    build_script_defines_the_macro_only_for_the_feature,
    tuning_constant_follows_the_feature,
    branch_tracking_sees_nesting_and_else,
);
