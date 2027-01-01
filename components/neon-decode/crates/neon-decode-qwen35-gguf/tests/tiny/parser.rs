// SPDX-License-Identifier: Apache-2.0
use super::tiny::{assemble, Kv, TensorSpec};
use neon_decode_qwen35_gguf::{row_bytes, Model};

// A different graph from the startup fixture: unequal FF/embedding widths,
// one layer of each kind, and a tokenizer with an actual merge.
fn build(case: &str) -> Vec<u8> {
    let mut kv = Kv::default();
    let arch = if case == "arch" { "qwen36" } else { "qwen35" };
    kv.string("general.architecture", arch);
    kv.u32("general.alignment", 32);
    kv.u32("qwen35.block_count", 2);
    kv.u32("qwen35.context_length", 64);
    kv.u32("qwen35.embedding_length", 256);
    kv.u32("qwen35.feed_forward_length", 512);
    kv.u32("qwen35.attention.head_count", 2);
    kv.u32("qwen35.attention.head_count_kv", 1);
    kv.u32("qwen35.attention.key_length", 32);
    kv.u32("qwen35.attention.value_length", 32);
    kv.f32("qwen35.rope.freq_base", 10_000_000.0);
    kv.u32("qwen35.rope.dimension_count", 16);
    let last = if case == "sections" { 2 } else { 1 };
    kv.u32_array("qwen35.rope.dimension_sections", &[4, 2, 1, last]);
    kv.f32("qwen35.attention.layer_norm_rms_epsilon", 1e-6);
    kv.u32("qwen35.full_attention_interval", 2);
    kv.u32("qwen35.ssm.conv_kernel", 2);
    kv.u32("qwen35.ssm.state_size", 16);
    kv.u32("qwen35.ssm.group_count", 2);
    kv.u32("qwen35.ssm.time_step_rank", 4);
    kv.u32("qwen35.ssm.inner_size", 64);
    if case != "bare" {
        let model = if case == "model" { "llama" } else { "gpt2" };
        let pre = if case == "pre" { "qwen2" } else { "qwen35" };
        let tokens = ["<unk>", "a", "b", "c", "d", "e", "f", "g"];
        let n = if case == "vocab" { 7 } else { 8 };
        kv.string("tokenizer.ggml.model", model);
        kv.string("tokenizer.ggml.pre", pre);
        kv.str_array("tokenizer.ggml.tokens", &tokens[..n]);
        kv.i32_array("tokenizer.ggml.token_type", &[2, 1, 1, 1, 6, 6, 1, 1]);
        kv.str_array("tokenizer.ggml.merges", &["a b"]);
        kv.u32("tokenizer.ggml.eos_token_id", 7);
        kv.string("tokenizer.chat_template", "<|im_start|>test");
    }

    let mut tensors = Vec::new();
    let mut add = |name: &str, dims: &[usize], kind| {
        let row = if kind == 99 {
            dims[0] * 4
        } else {
            row_bytes(kind, dims[0]).unwrap()
        };
        let len = row * dims[1..].iter().product::<usize>();
        tensors.push(TensorSpec {
            name: name.into(),
            dims: dims.into(),
            kind,
            data: (0..len).map(|i| (i * 31 + 7) as u8).collect(),
        });
    };
    add(
        "token_embd.weight",
        &[256, 8],
        if case == "kind" { 99 } else { 1 },
    );
    add("output_norm.weight", &[256], 0);
    if case != "bare" {
        add("output.weight", &[256, 8], 30);
    }
    if matches!(case, "fused" | "mixed") {
        add("blk.0.attn_qkv_gate.weight", &[256, 192], 12);
    }
    if case != "fused" {
        add("blk.0.attn_qkv.weight", &[256, 128], 14);
        add("blk.0.attn_gate.weight", &[256, 64], 0);
    }
    add("blk.0.ssm_conv1d.weight", &[2, 128], 0);
    add("blk.0.ssm_dt.bias", &[4], 0);
    if case != "missing" {
        add("blk.0.ssm_a", &[4], 0);
    }
    if case == "ambiguous" {
        add("blk.0.ssm_a.weight", &[4], 0);
    }
    add("blk.0.ssm_norm.weight", &[16], 0);
    add("blk.0.ssm_out.weight", &[64, 256], 0);
    if case == "fused" {
        add("blk.0.ssm_beta_alpha_cat.weight", &[256, 8], 8);
        add("blk.1.attn_qkv.weight", &[256, 192], 13);
    } else {
        add("blk.0.ssm_beta.weight", &[256, 4], 8);
        add("blk.0.ssm_alpha.weight", &[256, 4], 8);
        if case == "gate" {
            add("blk.1.attn_q.weight", &[256, 64], 12);
            add("blk.1.attn_gate.weight", &[256, 64], 0);
        } else {
            add("blk.1.attn_q.weight", &[256, 128], 12);
        }
        add("blk.1.attn_k.weight", &[256, 32], 0);
        add("blk.1.attn_v.weight", &[256, 32], 0);
    }
    add("blk.1.attn_output.weight", &[64, 256], 0);
    add("blk.1.attn_q_norm.weight", &[32], 0);
    add("blk.1.attn_k_norm.weight", &[32], 0);
    for i in 0..2 {
        let down = if i == 0 && case == "down" {
            [256, 512]
        } else {
            [512, 256]
        };
        let gate = if i == 0 { 8 } else { 0 };
        add(&format!("blk.{i}.attn_norm.weight"), &[256], 0);
        add(&format!("blk.{i}.post_attention_norm.weight"), &[256], 0);
        add(&format!("blk.{i}.ffn_gate.weight"), &[256, 512], gate);
        add(&format!("blk.{i}.ffn_up.weight"), &[256, 512], 0);
        add(&format!("blk.{i}.ffn_down.weight"), &down, 0);
    }
    if case == "duplicate" {
        add("output_norm.weight", &[256], 0);
    }
    assemble(kv, &tensors)
}

#[test]
fn split_graph_and_tokenizer_spans() {
    let bytes = build("split");
    let mut m = Model::parse(&bytes).unwrap();
    let h = &mut m.hp;
    assert_eq!(
        (h.layers, h.embd, h.ff, h.context, h.vocab),
        (2, 256, 512, 64, 8)
    );
    assert_eq!(
        (h.heads, h.kv_heads, h.head_dim, h.value_dim),
        (2, 1, 32, 32)
    );
    assert_eq!(
        (h.conv, h.inner, h.state, h.rank, h.groups),
        (2, 64, 16, 4, 2)
    );
    assert_eq!((h.rope_dim, h.sections), (16, [4, 2, 1, 1]));
    assert_eq!((h.eps, h.freq_base, h.interval), (1e-6, 10_000_000.0, 2));
    for interval in [0, 1, 2, 4] {
        h.interval = interval;
        assert_eq!(
            [0, 1, 2].map(|i| h.recurrent(i)),
            [interval > 1, interval > 2, false]
        );
    }

    assert_eq!(m.tokens, ["<unk>", "a", "b", "c", "d", "e", "f", "g"]);
    assert_eq!(m.token_types, [2, 1, 1, 1, 6, 6, 1, 1]);
    assert_eq!(m.merges, ["a b"]);
    assert_eq!(m.template, "<|im_start|>test");
    assert_eq!(m.eos, Some(7));
    let keys = m
        .tokenizer_spans
        .iter()
        .map(|s| {
            let raw = &bytes[s.clone()];
            let n = u64::from_le_bytes(raw[..8].try_into().unwrap()) as usize;
            std::str::from_utf8(&raw[8..8 + n])
                .unwrap()
                .strip_prefix("tokenizer.ggml.")
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            "model",
            "pre",
            "tokens",
            "token_type",
            "merges",
            "eos_token_id"
        ]
    );
    assert!(m.tokenizer_spans.windows(2).all(|s| s[0].end == s[1].start));
    let embd = &m.tensors["token_embd.weight"];
    assert_eq!(embd.dims, [256, 8]);
    assert_eq!((embd.kind, embd.len), (1, 256 * 8 * 2));
    assert_eq!(embd.bytes(&bytes).unwrap()[..3], [7, 38, 69]);
    assert!(m.tensors.contains_key("blk.0.ssm_beta.weight"));
    assert!(!m.tensors.contains_key("blk.0.attn_qkv_gate.weight"));
    assert_eq!(m.tensors["blk.1.attn_q.weight"].dims, [256, 128]);
    assert_eq!(m.tensors["blk.0.ssm_a"].dims, [4]);
}

#[test]
fn layouts_and_optional_metadata() {
    let fused = Model::parse(&build("fused")).unwrap();
    assert_eq!(fused.tensors["blk.0.attn_qkv_gate.weight"].dims, [256, 192]);
    assert_eq!(
        fused.tensors["blk.0.ssm_beta_alpha_cat.weight"].dims,
        [256, 8]
    );
    assert_eq!(fused.tensors["blk.1.attn_qkv.weight"].dims, [256, 192]);
    assert!(!fused.tensors.contains_key("blk.1.attn_q.weight"));
    let gate = Model::parse(&build("gate")).unwrap();
    for name in ["blk.1.attn_q.weight", "blk.1.attn_gate.weight"] {
        assert_eq!(gate.tensors[name].dims, [256, 64]);
    }
    let m = Model::parse(&build("bare")).unwrap();
    assert!(m.tokens.is_empty() && m.token_types.is_empty() && m.merges.is_empty());
    assert!(m.template.is_empty() && m.tokenizer_spans.is_empty());
    assert_eq!(m.eos, None);
    assert!(!m.tensors.contains_key("output.weight"));
}

#[test]
fn refuses_malformed_gguf_for_the_right_reason() {
    for (case, reason) in [
        ("arch", "general.architecture is not qwen35"),
        ("down", "tensor blk.0.ffn_down.weight has dims"),
        ("missing", "missing tensor for ssm_a"),
        ("ambiguous", "ambiguous tensors for ssm_a"),
        ("mixed", "mixes fused and split GDN"),
        ("kind", "unsupported GGML tensor type 99"),
        ("duplicate", "duplicate GGUF tensor output_norm.weight"),
        ("sections", "dimension_sections sum"),
        ("model", "tokenizer.ggml.model"),
        ("pre", "tokenizer.ggml.pre"),
        ("vocab", "tokenizer.ggml.tokens has 7 entries"),
    ] {
        let error = Model::parse(&build(case)).unwrap_err();
        assert!(error.contains(reason), "{case}: {error}");
    }
    let mut bytes = build("split");
    assert!(Model::parse(&bytes[..bytes.len() / 2]).is_err());
    assert!(Model::parse(&bytes[..bytes.len() - 1]).is_err());
    bytes[0] = b'X';
    assert_eq!(Model::parse(&bytes).unwrap_err(), "bad GGUF magic");
    bytes[0] = b'G';
    bytes[4] = 2;
    assert_eq!(
        Model::parse(&bytes).unwrap_err(),
        "unsupported GGUF version 2"
    );
    bytes[4] = 3;
    // Offset follows the name, rank, one dimension and kind. Point the
    // second tensor at the first tensor's data.
    let name = b"output_norm.weight";
    let offset =
        bytes.windows(name.len()).position(|s| s == name).unwrap() + name.len() + 4 + 8 + 4;
    bytes[offset..offset + 8].fill(0);
    assert_eq!(
        Model::parse(&bytes).unwrap_err(),
        "overlapping GGUF tensor data"
    );
}
