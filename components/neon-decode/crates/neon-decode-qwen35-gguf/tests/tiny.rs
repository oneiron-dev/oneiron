// SPDX-License-Identifier: Apache-2.0
//! Equal logical weights expose changes in row layout and cache behavior.
//! The NumPy prefixes below also check the graph independently.

#[allow(dead_code)]
#[path = "support/tiny.rs"]
mod tiny;

#[path = "tiny/parser.rs"]
mod parser;
#[path = "tiny/quant.rs"]
mod quant;
#[path = "tiny/startup.rs"]
mod startup;

use neon_decode_qwen35_gguf::{forward, CpuCache, Model};
use std::sync::LazyLock;
use tiny::{byte_id, byte_ids, record_sequences as seqs, tiny_with, Opts, EMBD, VOCAB};

static SPLIT: LazyLock<Vec<u8>> = LazyLock::new(tiny::tiny);
static FUSED: LazyLock<Vec<u8>> = LazyLock::new(tiny::tiny_fused);
static MIXED: LazyLock<(Vec<u8>, Vec<u8>)> = LazyLock::new(tiny::mixed);

fn parse(data: &[u8]) -> Model {
    Model::parse(data).expect("tiny fixture must parse")
}

fn batch(data: &[u8], ids: &[u32]) -> Vec<f32> {
    forward(&parse(data), data, &mut CpuCache::default(), ids).unwrap()
}

fn stepped(data: &[u8], ids: &[u32]) -> Vec<Vec<f32>> {
    let model = parse(data);
    let mut cache = CpuCache::default();
    ids.chunks(1)
        .map(|token| forward(&model, data, &mut cache, token).unwrap())
        .collect()
}

fn assert_close_tol(a: &[f32], b: &[f32], tol: f32, ctx: &str) {
    assert_eq!(a.len(), b.len(), "{ctx}: logit count");
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        assert!(
            x.is_finite() && y.is_finite() && (x - y).abs() <= tol * (1. + y.abs()),
            "{ctx}: logit {i}: {x} vs {y}"
        );
    }
}

fn varying(row: &[f32]) {
    assert_eq!(row.len(), VOCAB);
    assert!(row.iter().all(|v| v.is_finite()));
    let mean = row.iter().sum::<f32>() / VOCAB as f32;
    let var = row.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / VOCAB as f32;
    assert!(var > 1e-3, "logit variance {var}");
}

fn distinct(a: &[f32], b: &[f32]) {
    assert!(a.iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-2));
}

#[test]
fn parses_tiny_metadata_vocab_and_tensors() {
    let m = parse(&SPLIT);
    let h = &m.hp;
    assert_eq!(
        (h.layers, h.embd, h.ff, h.vocab, h.context),
        (4, 256, 256, 260, 512)
    );
    assert_eq!(
        (h.heads, h.kv_heads, h.head_dim, h.value_dim),
        (4, 2, 64, 64)
    );
    assert_eq!(
        (h.conv, h.inner, h.state, h.rank, h.groups),
        (4, 256, 32, 8, 4)
    );
    assert_eq!((h.rope_dim, h.sections), (16, [3, 3, 2, 0]));
    assert_eq!((h.eps, h.freq_base, h.interval), (1e-6, 10_000_000., 4));
    assert_eq!(
        [0, 1, 2, 3].map(|i| h.recurrent(i)),
        [true, true, true, false]
    );

    assert_eq!(m.tokens.len(), VOCAB);
    assert_eq!(
        m.tokens[..4],
        ["<|endoftext|>", "<|im_start|>", "<|im_end|>", "<|fim_pad|>"]
    );
    assert_eq!(
        (tiny::EOS_ID, tiny::IM_START_ID, tiny::IM_END_ID),
        (0, 1, 2)
    );
    assert_eq!(m.eos, Some(0));
    assert_eq!(m.template, tiny::TEMPLATE);
    assert!(m.merges.is_empty());
    assert_eq!(m.token_types[..4], [3; 4]);
    assert_eq!(m.token_types[4..], [6; 256]);
    let bytes = [b'A', b' ', b'\n', 0, 255, 161, 127];
    assert_eq!(
        bytes.map(tiny::byte_char),
        ['A', 'Ġ', 'Ċ', 'Ā', 'ÿ', '¡', 'ġ']
    );
    let mut seen = std::collections::HashSet::new();
    for b in 0..=255 {
        assert_eq!(m.tokens[byte_id(b) as usize], tiny::byte_token(b));
        assert!(
            seen.insert(tiny::byte_char(b)),
            "byte char collision at {b}"
        );
    }

    let t = &m.tensors;
    for name in ["token_embd.weight", "output.weight"] {
        assert_eq!(t[name].dims, [EMBD, VOCAB]);
    }
    assert_eq!(t["token_embd.weight"].kind, 1);
    assert_eq!(t["output_norm.weight"].dims, [EMBD]);
    for i in 0..4 {
        let dims = |leaf: &str| t[&format!("blk.{i}.{leaf}")].dims.as_slice();
        for leaf in ["attn_norm.weight", "post_attention_norm.weight"] {
            assert_eq!(dims(leaf), [EMBD]);
        }
        for leaf in ["ffn_gate.weight", "ffn_up.weight", "ffn_down.weight"] {
            assert_eq!(dims(leaf), [256, 256]);
        }
        if i < 3 {
            assert_eq!(dims("attn_qkv.weight"), [256, 512]);
            assert_eq!(dims("attn_gate.weight"), [256, 256]);
            assert_eq!(dims("ssm_conv1d.weight"), [4, 512]);
            assert_eq!(dims("ssm_dt.bias"), [8]);
            assert_eq!(dims("ssm_a"), [8]);
            assert_eq!(dims("ssm_beta.weight"), [256, 8]);
            assert_eq!(dims("ssm_alpha.weight"), [256, 8]);
            assert_eq!(dims("ssm_norm.weight"), [32]);
            assert_eq!(dims("ssm_out.weight"), [256, 256]);
        } else {
            assert_eq!(dims("attn_q.weight"), [256, 512]);
            assert_eq!(dims("attn_k.weight"), [256, 128]);
            assert_eq!(dims("attn_v.weight"), [256, 128]);
            assert_eq!(dims("attn_output.weight"), [256, 256]);
            assert_eq!(dims("attn_q_norm.weight"), [64]);
            assert_eq!(dims("attn_k_norm.weight"), [64]);
            assert!(!t.contains_key("blk.3.attn_gate.weight"));
        }
    }
}

/// Independent NumPy graph (out/audit/tiny_golden.py): no shared layer
/// code or dequantizer. Check a few non-adjacent prefixes, not just the
/// self-consistency of split and concatenated projections.
#[test]
fn known_tiny_logits() {
    let seq = stepped(&SPLIT, &byte_ids(b"hello world"));
    for (n, winner, sample) in [
        (
            2usize,
            101usize,
            [1.7844014f32, -0.2326263, -1.4506087, -0.717531],
        ),
        (5, 20, [1.459895, 0.318337, 0.6080952, -0.9758492]),
        (11, 251, [1.4745556, 0.2792836, 0.5383829, 0.3289723]),
    ] {
        let logits = &seq[n - 1];
        assert!(logits.iter().all(|&v| v <= logits[winner]));
        assert_close_tol(
            &[logits[winner], logits[0], logits[100], logits[259]],
            &sample,
            0.003,
            "NumPy graph",
        );
    }
}

fn check_prefixes(data: &[u8], ids: &[u32]) -> Vec<f32> {
    let whole = batch(data, ids);
    varying(&whole);
    let steps = stepped(data, ids);
    assert_eq!(steps.len(), ids.len());
    assert_close_tol(steps.last().unwrap(), &whole, 1e-4, "final");
    for (i, row) in steps.iter().enumerate() {
        let prefix = batch(data, &ids[..=i]);
        assert_close_tol(&prefix, row, 1e-4, &format!("prefix {}", i + 1));
    }
    whole
}

#[test]
fn logical_weights_agree_across_split_and_fused_layouts() {
    let t = parse(&FUSED).tensors;
    assert_eq!(t["blk.0.attn_qkv_gate.weight"].dims, [256, 768]);
    assert_eq!(t["blk.0.ssm_beta_alpha_cat.weight"].dims, [256, 16]);
    assert!(!t.contains_key("blk.0.attn_qkv.weight"));
    assert!(!t.contains_key("blk.0.ssm_beta.weight"));

    for q8_beta_alpha in [false, true] {
        let base = Opts {
            q8_beta_alpha,
            ..Opts::default()
        };
        let split = tiny_with(base);
        let tied = tiny_with(Opts {
            tied_output: true,
            ..base
        });
        assert!(!parse(&tied).tensors.contains_key("output.weight"));
        let t = parse(&split).tensors;
        for leaf in ["blk.0.ssm_beta.weight", "blk.0.ssm_alpha.weight"] {
            assert_eq!(t[leaf].kind, if q8_beta_alpha { 8 } else { 0 });
        }

        let ids = seqs();
        let mut outputs = vec![];
        for seq in &ids {
            let want = check_prefixes(&split, seq);
            engine_bits::assert_bits(&batch(&split, seq), &want, "determinism");
            if !q8_beta_alpha {
                assert_close_tol(&check_prefixes(&FUSED, seq), &want, 1e-4, "all fused");
            }
            let other = batch(&tied, seq);
            varying(&other);
            distinct(&other, &want);
            outputs.push(want);
        }
        for pair in outputs.windows(2) {
            distinct(&pair[0], &pair[1]);
        }

        for opts in layouts(base) {
            let data = tiny_with(opts);
            let t = parse(&data).tensors;
            let alpha = opts.fused_beta_alpha && !opts.beta_alpha_cat;
            assert_eq!(t.contains_key("blk.0.ssm_beta_alpha.weight"), alpha);
            assert_eq!(
                t.contains_key("blk.0.ssm_beta_alpha_cat.weight"),
                opts.beta_alpha_cat
            );
            if opts.attn_gate_split {
                assert_eq!(t["blk.3.attn_q.weight"].dims, [256, 256]);
                assert_eq!(t["blk.3.attn_gate.weight"].dims, [256, 256]);
            }
            if opts.fused_attn_qkv {
                assert!(!t.contains_key("blk.3.attn_q.weight"));
                assert_eq!(t["blk.3.attn_qkv.weight"].dims, [256, 768]);
            }
            for (seq, want) in ids.iter().zip(&outputs) {
                assert_close_tol(&batch(&data, seq), want, 1e-4, &format!("{opts:?}"));
            }
        }
    }
}

fn layouts(base: Opts) -> Vec<Opts> {
    let mut variants = vec![];
    let beta = [(false, false), (true, false), (true, true)];
    let attention = [(false, false), (true, false), (false, true)];
    for fused_gdn_qkvz in [false, true] {
        for (fused_beta_alpha, beta_alpha_cat) in beta {
            for (fused_attn_qkv, attn_gate_split) in attention {
                variants.push(Opts {
                    fused_gdn_qkvz,
                    fused_beta_alpha,
                    beta_alpha_cat,
                    fused_attn_qkv,
                    attn_gate_split,
                    ..base
                });
            }
        }
    }
    variants
}

#[test]
fn cache_clone_branches_and_continuation_match_fresh_runs() {
    let model = parse(&SPLIT);
    let mut ids = byte_ids(b"hello world");
    ids.extend([tiny::IM_END_ID, byte_id(b'!')]);
    let (prefix, suffix) = ids.split_at(5);
    let run =
        |cache: &mut CpuCache, tokens: &[u32]| forward(&model, &SPLIT, cache, tokens).unwrap();
    let mut cache = CpuCache::default();
    run(&mut cache, prefix);
    let branch = run(&mut cache.clone(), suffix);
    engine_bits::assert_bits(&run(&mut cache.clone(), suffix), &branch, "branches");
    engine_bits::assert_bits(&run(&mut cache, suffix), &branch, "original");
    let whole = batch(&SPLIT, &ids);
    assert_close_tol(&branch, &whole, 1e-4, "clone continuation");
    let mut cache = CpuCache::default();
    run(&mut cache, prefix);
    for (i, token) in suffix.chunks(1).enumerate() {
        let row = run(&mut cache, token);
        let want = batch(&SPLIT, &ids[..=prefix.len() + i]);
        assert_close_tol(&row, &want, 1e-4, "stepped continuation");
    }
}

#[test]
fn packed_mixed_weights_match_expanded_f32() {
    let (packed, expanded) = &*MIXED;
    let model = parse(packed);
    for kind in [0, 1, 8, 12, 13, 14, 30] {
        assert!(model.tensors.values().any(|t| t.kind == kind));
    }
    let ids = byte_ids(b"abcde");
    let expected = batch(expanded, &ids);
    varying(&expected);
    engine_bits::assert_bits(&batch(packed, &ids), &expected, "mixed batch");
    engine_bits::assert_bits(
        stepped(packed, &ids).last().unwrap(),
        &expected,
        "mixed stream",
    );
}

#[test]
fn parse_rejects_truncation_bad_magic_and_wrong_arch() {
    assert!(Model::parse(&SPLIT[..SPLIT.len() / 2]).is_err());
    let at = SPLIT.windows(6).position(|w| w == b"qwen35").unwrap();
    for (offset, byte) in [(0, b'X'), (at + 5, b'6')] {
        let mut bad = SPLIT.clone();
        bad[offset] = byte;
        assert!(Model::parse(&bad).is_err());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn metal_forward_matches_cpu() {
    use neon_decode_qwen35_gguf::metal::{forward, Device, MetalCache};
    let (packed, expanded) = &*MIXED;
    for (data, oracle, records, tolerance) in [
        (&*SPLIT, &*SPLIT, seqs(), 0.02),
        (packed, expanded, vec![byte_ids(b"abcde")], 0.05),
    ] {
        let device = Device::new(&parse(data), data).unwrap();
        assert!(device.bytes() > 0);
        for ids in records {
            let got = forward(&device, &mut MetalCache::default(), &ids).unwrap();
            assert_close_tol(&got, &batch(oracle, &ids), tolerance, "Metal batch");
            let mut cache = MetalCache::default();
            for (i, token) in ids.chunks(1).enumerate() {
                let row = forward(&device, &mut cache, token).unwrap();
                assert_close_tol(&row, &batch(oracle, &ids[..=i]), 0.02, "Metal step");
            }
        }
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
    let (info, check) =
        metal::startup_check().expect("the Metal device and library must be available on macOS");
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
    assert!(
        check.passed,
        "startup parity check failed: {:?}",
        check.failure
    );
    assert_eq!(check.failure, None);
    assert!(!check.incomplete);
    assert_eq!(check.argmax_mismatches, 0);
    let cases: usize = startup_check::fixtures()
        .expect("fixtures")
        .iter()
        .map(|f| f.cases.len())
        .sum();
    assert_eq!(
        check.comparisons as usize,
        2 * cases,
        "every case, batch and stepped"
    );
    // A device admitted afterwards carries the same cached result.
    let device = Device::new(&parse(&SPLIT), &SPLIT).unwrap();
    assert_eq!(device.startup_check(), &check);
    assert_eq!(device.info(), &info);
}

include!("../../../tests/support/cases.rs");

cases!(
    engine_bits,
    "tiny/engine_bits.rs",
    all_layouts_match_scalar_through_block_and_plan_changes,
    packed_bytes_at_most_bound_and_bit_identity,
    branches_refusals_and_reset_preserve_reference_bits,
);

cases!(
    metal_error_text,
    "tiny/metal_error_text.rs",
    no_error_string_interpolates_a_path,
    searched_paths_reach_only_the_search_and_stderr,
    the_library_errors_name_no_path,
    bridge_uses_no_filesystem_api,
    call_spans_skip_literals_and_comments,
);

cases!(
    metal_tuning_env,
    "tiny/metal_tuning_env.rs",
    every_environment_read_lies_in_the_tuning_branch,
    exactly_the_seven_names_occur,
    release_branch_compiles_in_the_unset_defaults,
    build_script_defines_the_macro_only_for_the_feature,
    tuning_constant_follows_the_feature,
    branch_tracking_sees_nesting_and_else,
);
