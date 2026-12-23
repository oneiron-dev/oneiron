// SPDX-License-Identifier: Apache-2.0
//! Deterministic >64 MiB Qwen3.5 Q4_K_M GGUF v3 fixture generator (std + quant only).
//!
//! Produces a valid Qwen3.5 hybrid model (8 layers: 6 recurrent GDN + 2 full GQA
//! attention, interval=4, embd=1024, ff=3072, heads=8, kv_heads=2, head_dim=128,
//! state=64, rank=16, groups=8, vocab=260, context=512) using the exact Recipe G
//! Q4_K_M quantization mix (Q4_K / Q5_K / Q6_K / Q8_0 / F16 / F32).
//!
//! Both the on-disk GGUF file (~67.6 MiB) and the expanded F32 matrix panel copy
//! (~434 MiB) exceed the default 64 MiB PACKED_BYTES_AT_MOST bound, exercising
//! the unpacked on-the-fly dequantize-and-interleave path at default settings
//! while still fitting comfortably in RAM when `--packed-bytes-at-most` is raised.
//!
//! Usage:
//!   make_qwen35_above_pack OUT.gguf

use neon_decode_qwen35_gguf::{f32_to_f16, row_bytes, CpuPlan, Model};
use std::{env, fs, path::Path};

const LAYERS: usize = 8;
const EMBD: usize = 1024;
const FF: usize = 3072;
const HEADS: usize = 8;
const KV_HEADS: usize = 2;
const HEAD_DIM: usize = 128;
const VALUE_DIM: usize = 128;
const INTERVAL: usize = 4;
const ROPE_DIM: usize = 32;
const SECTIONS: [u32; 4] = [6, 5, 5, 0];
const CONV: usize = 4;
const STATE: usize = 64;
const RANK: usize = 16;
const GROUPS: usize = 8;
const INNER: usize = RANK * STATE; // 1024
const VOCAB: usize = 260;
const CONTEXT: usize = 512;
const EPS: f32 = 1e-6;
const FREQ_BASE: f32 = 10_000_000.0;

const GDN_KEY_DIM: usize = GROUPS * STATE; // 512
const CONV_DIM: usize = 2 * GDN_KEY_DIM + INNER; // 2048
const Q_DIM: usize = HEADS * HEAD_DIM; // 1024
const KV_DIM: usize = KV_HEADS * HEAD_DIM; // 256

const BYTE_OFFSET: usize = 4;
const EOS_ID: u32 = 0;
const PAD_ID: u32 = 3;
const SPECIAL_TOKENS: [&str; 4] = ["<|endoftext|>", "<|im_start|>", "<|im_end|>", "<|fim_pad|>"];
const TEMPLATE: &str = "{% for message in messages %}<|im_start|>{{ message.role }}\n{{ message.content }}<|im_end|>\n{% endfor %}{% if add_generation_prompt %}<|im_start|>assistant\n{% endif %}";

const GGML_F32: u32 = 0;
const GGML_F16: u32 = 1;
const GGML_Q8_0: u32 = 8;
const GGML_Q4_K: u32 = 12;
const GGML_Q5_K: u32 = 13;
const GGML_Q6_K: u32 = 14;
const ALIGNMENT: usize = 32;

fn recurrent(i: usize) -> bool {
    (i + 1) % INTERVAL != 0
}

fn byte_char(byte: u8) -> char {
    let b = u32::from(byte);
    let printable = (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
    if printable {
        char::from_u32(b).unwrap()
    } else {
        let mut rank = 0u32;
        for x in 0..b {
            let p = (33..=126).contains(&x) || (161..=172).contains(&x) || (174..=255).contains(&x);
            if !p {
                rank += 1;
            }
        }
        char::from_u32(256 + rank).unwrap()
    }
}

fn tokens() -> Vec<String> {
    let mut out: Vec<String> = SPECIAL_TOKENS.iter().map(|s| (*s).to_string()).collect();
    for b in 0..=255u8 {
        out.push(byte_char(b).to_string());
    }
    assert_eq!(out.len(), VOCAB);
    out
}

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn uniform_pm1(&mut self) -> f32 {
        ((self.next_u64() >> 11) as f64 / 9_007_199_254_740_992.0 * 2.0 - 1.0) as f32
    }
    fn uniform(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.uniform_pm1() * 0.5 + 0.5) * (hi - lo)
    }
    fn fill_bytes(&mut self, buf: &mut [u8]) {
        let mut chunks = buf.chunks_exact_mut(8);
        for c in &mut chunks {
            c.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        let rem = chunks.into_remainder();
        if !rem.is_empty() {
            let tail = self.next_u64().to_le_bytes();
            rem.copy_from_slice(&tail[..rem.len()]);
        }
    }
}

struct TensorSpec {
    name: String,
    dims: Vec<usize>,
    kind: u32,
    data: Vec<u8>,
}

fn f32_vec(name: &str, values: &[f32]) -> TensorSpec {
    let mut data = Vec::with_capacity(values.len() * 4);
    for &v in values {
        data.extend_from_slice(&v.to_le_bytes());
    }
    TensorSpec { name: name.to_string(), dims: vec![values.len()], kind: GGML_F32, data }
}

fn f32_matrix(name: &str, rows: usize, cols: usize, bound: f32, rng: &mut Rng) -> TensorSpec {
    let mut data = Vec::with_capacity(rows * cols * 4);
    for _ in 0..(rows * cols) {
        data.extend_from_slice(&(rng.uniform_pm1() * bound).to_le_bytes());
    }
    TensorSpec { name: name.to_string(), dims: vec![cols, rows], kind: GGML_F32, data }
}

fn f16_matrix(name: &str, rows: usize, cols: usize, bound: f32, rng: &mut Rng) -> TensorSpec {
    let mut data = Vec::with_capacity(rows * cols * 2);
    for _ in 0..(rows * cols) {
        data.extend_from_slice(&f32_to_f16(rng.uniform_pm1() * bound).to_le_bytes());
    }
    TensorSpec { name: name.to_string(), dims: vec![cols, rows], kind: GGML_F16, data }
}

/// Deterministic Recipe-G quantized matrix (Q4_K, Q5_K, Q6_K, Q8_0).
/// Every super-block has clean finite scales keeping projections O(1) RMS.
fn quant_matrix(name: &str, rows: usize, cols: usize, kind: u32, rng: &mut Rng) -> TensorSpec {
    let rb = row_bytes(kind, cols).unwrap();
    let mut data = vec![0u8; rb * rows];
    rng.fill_bytes(&mut data);
    match kind {
        GGML_Q8_0 => {
            let scale_f16 = f32_to_f16(1.0 / (64.0 * (cols as f32).sqrt())).to_le_bytes();
            for blk in data.chunks_exact_mut(34) {
                blk[0..2].copy_from_slice(&scale_f16);
                for q in &mut blk[2..34] {
                    if *q == 0x80 {
                        *q = 0x81;
                    }
                }
            }
        }
        GGML_Q4_K => {
            // scale=1, min=8 on all 8 sub-blocks; d chosen so RMS(dot) ~ 1.
            let d = f32_to_f16(1.0 / (4.0 * (cols as f32).sqrt())).to_le_bytes();
            for blk in data.chunks_exact_mut(144) {
                blk[0..2].copy_from_slice(&d);
                blk[2..4].copy_from_slice(&d);
                blk[4..8].fill(1);
                blk[8..12].fill(8);
                blk[12..16].fill(1 | 128);
            }
        }
        GGML_Q5_K => {
            // scale=1, min=16 on all 8 sub-blocks.
            let d = f32_to_f16(1.0 / (8.0 * (cols as f32).sqrt())).to_le_bytes();
            for blk in data.chunks_exact_mut(176) {
                blk[0..2].copy_from_slice(&d);
                blk[2..4].copy_from_slice(&d);
                blk[4..8].fill(1);
                blk[8..12].fill(16 | 64);
                blk[12..16].fill(1);
            }
        }
        GGML_Q6_K => {
            // scales[16] = +1; offset is 32 so value = d * (q - 32).
            let d = f32_to_f16(1.0 / (16.0 * (cols as f32).sqrt())).to_le_bytes();
            for blk in data.chunks_exact_mut(210) {
                blk[192..208].fill(1);
                blk[208..210].copy_from_slice(&d);
            }
        }
        _ => unreachable!("unexpected quant kind {kind}"),
    }
    TensorSpec { name: name.to_string(), dims: vec![cols, rows], kind, data }
}

fn align_up(v: usize, alignment: usize) -> usize {
    v.div_ceil(alignment) * alignment
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u64).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

struct Kv {
    buf: Vec<u8>,
    count: u64,
}
impl Kv {
    fn new() -> Self {
        Self { buf: Vec::new(), count: 0 }
    }
    fn key(&mut self, name: &str) {
        put_str(&mut self.buf, name);
        self.count += 1;
    }
    fn u32(&mut self, name: &str, v: u32) {
        self.key(name);
        self.buf.extend_from_slice(&4u32.to_le_bytes());
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, name: &str, v: f32) {
        self.key(name);
        self.buf.extend_from_slice(&6u32.to_le_bytes());
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn boolean(&mut self, name: &str, v: bool) {
        self.key(name);
        self.buf.extend_from_slice(&7u32.to_le_bytes());
        self.buf.push(u8::from(v));
    }
    fn string(&mut self, name: &str, v: &str) {
        self.key(name);
        self.buf.extend_from_slice(&8u32.to_le_bytes());
        put_str(&mut self.buf, v);
    }
    fn str_array(&mut self, name: &str, values: &[String]) {
        self.key(name);
        self.buf.extend_from_slice(&9u32.to_le_bytes());
        self.buf.extend_from_slice(&8u32.to_le_bytes());
        self.buf.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for v in values {
            put_str(&mut self.buf, v);
        }
    }
    fn u32_array(&mut self, name: &str, values: &[u32]) {
        self.key(name);
        self.buf.extend_from_slice(&9u32.to_le_bytes());
        self.buf.extend_from_slice(&4u32.to_le_bytes());
        self.buf.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for &v in values {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
    }
    fn i32_array(&mut self, name: &str, values: &[i32]) {
        self.key(name);
        self.buf.extend_from_slice(&9u32.to_le_bytes());
        self.buf.extend_from_slice(&5u32.to_le_bytes());
        self.buf.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for &v in values {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
    }
}

fn build_gguf() -> Vec<u8> {
    let mut rng = Rng(0xA150_641B_2026_1223);
    let norm = |n: usize, r: &mut Rng| -> Vec<f32> { (0..n).map(|_| r.uniform(0.85, 1.15)).collect() };
    let mut tensors: Vec<TensorSpec> = Vec::new();
    tensors.push(f16_matrix("token_embd.weight", VOCAB, EMBD, 0.35, &mut rng));
    tensors.push(f32_vec("output_norm.weight", &norm(EMBD, &mut rng)));
    tensors.push(quant_matrix("output.weight", VOCAB, EMBD, GGML_Q6_K, &mut rng));

    for i in 0..LAYERS {
        let p = format!("blk.{i}");
        tensors.push(f32_vec(&format!("{p}.attn_norm.weight"), &norm(EMBD, &mut rng)));
        tensors.push(f32_vec(&format!("{p}.post_attention_norm.weight"), &norm(EMBD, &mut rng)));
        if recurrent(i) {
            tensors.push(quant_matrix(&format!("{p}.attn_qkv.weight"), CONV_DIM, EMBD, GGML_Q5_K, &mut rng));
            tensors.push(quant_matrix(&format!("{p}.attn_gate.weight"), INNER, EMBD, GGML_Q4_K, &mut rng));
            tensors.push(f32_matrix(&format!("{p}.ssm_conv1d.weight"), CONV_DIM, CONV, 0.35, &mut rng));
            let dt: Vec<f32> = (0..RANK).map(|_| rng.uniform(-1.5, 0.5)).collect();
            let a: Vec<f32> = (0..RANK).map(|_| rng.uniform(-1.0, -0.2)).collect();
            tensors.push(f32_vec(&format!("{p}.ssm_dt.bias"), &dt));
            tensors.push(f32_vec(&format!("{p}.ssm_a"), &a));
            tensors.push(quant_matrix(&format!("{p}.ssm_beta.weight"), RANK, EMBD, GGML_Q8_0, &mut rng));
            tensors.push(quant_matrix(&format!("{p}.ssm_alpha.weight"), RANK, EMBD, GGML_Q8_0, &mut rng));
            tensors.push(f32_vec(&format!("{p}.ssm_norm.weight"), &norm(STATE, &mut rng)));
            tensors.push(quant_matrix(&format!("{p}.ssm_out.weight"), EMBD, INNER, GGML_Q5_K, &mut rng));
        } else {
            tensors.push(quant_matrix(&format!("{p}.attn_q.weight"), 2 * Q_DIM, EMBD, GGML_Q4_K, &mut rng));
            tensors.push(quant_matrix(&format!("{p}.attn_k.weight"), KV_DIM, EMBD, GGML_Q4_K, &mut rng));
            tensors.push(quant_matrix(&format!("{p}.attn_v.weight"), KV_DIM, EMBD, GGML_Q6_K, &mut rng));
            tensors.push(quant_matrix(&format!("{p}.attn_output.weight"), EMBD, Q_DIM, GGML_Q4_K, &mut rng));
            tensors.push(f32_vec(&format!("{p}.attn_q_norm.weight"), &norm(HEAD_DIM, &mut rng)));
            tensors.push(f32_vec(&format!("{p}.attn_k_norm.weight"), &norm(HEAD_DIM, &mut rng)));
        }
        tensors.push(quant_matrix(&format!("{p}.ffn_gate.weight"), FF, EMBD, GGML_Q4_K, &mut rng));
        tensors.push(quant_matrix(&format!("{p}.ffn_up.weight"), FF, EMBD, GGML_Q4_K, &mut rng));
        tensors.push(quant_matrix(&format!("{p}.ffn_down.weight"), EMBD, FF, GGML_Q6_K, &mut rng));
    }

    let mut kv = Kv::new();
    kv.string("general.architecture", "qwen35");
    kv.string("general.name", "qwen35-above-pack-q4km");
    kv.u32("general.alignment", ALIGNMENT as u32);
    kv.u32("qwen35.block_count", LAYERS as u32);
    kv.u32("qwen35.context_length", CONTEXT as u32);
    kv.u32("qwen35.embedding_length", EMBD as u32);
    kv.u32("qwen35.feed_forward_length", FF as u32);
    kv.u32("qwen35.attention.head_count", HEADS as u32);
    kv.u32("qwen35.attention.head_count_kv", KV_HEADS as u32);
    kv.u32("qwen35.attention.key_length", HEAD_DIM as u32);
    kv.u32("qwen35.attention.value_length", VALUE_DIM as u32);
    kv.f32("qwen35.attention.layer_norm_rms_epsilon", EPS);
    kv.u32("qwen35.rope.dimension_count", ROPE_DIM as u32);
    kv.u32_array("qwen35.rope.dimension_sections", &SECTIONS);
    kv.f32("qwen35.rope.freq_base", FREQ_BASE);
    kv.u32("qwen35.ssm.conv_kernel", CONV as u32);
    kv.u32("qwen35.ssm.state_size", STATE as u32);
    kv.u32("qwen35.ssm.group_count", GROUPS as u32);
    kv.u32("qwen35.ssm.time_step_rank", RANK as u32);
    kv.u32("qwen35.ssm.inner_size", INNER as u32);
    kv.u32("qwen35.full_attention_interval", INTERVAL as u32);
    kv.string("tokenizer.ggml.model", "gpt2");
    kv.string("tokenizer.ggml.pre", "qwen35");
    kv.str_array("tokenizer.ggml.tokens", &tokens());
    let mut types = vec![3i32; BYTE_OFFSET];
    types.extend(vec![6i32; 256]);
    kv.i32_array("tokenizer.ggml.token_type", &types);
    kv.str_array("tokenizer.ggml.merges", &[]);
    kv.u32("tokenizer.ggml.eos_token_id", EOS_ID);
    kv.u32("tokenizer.ggml.bos_token_id", EOS_ID);
    kv.u32("tokenizer.ggml.padding_token_id", PAD_ID);
    kv.boolean("tokenizer.ggml.add_bos_token", false);
    kv.boolean("tokenizer.ggml.add_eos_token", false);
    kv.string("tokenizer.chat_template", TEMPLATE);

    let mut out = Vec::new();
    out.extend_from_slice(b"GGUF");
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(tensors.len() as u64).to_le_bytes());
    out.extend_from_slice(&kv.count.to_le_bytes());
    out.extend_from_slice(&kv.buf);

    let mut offset = 0usize;
    let mut offsets = Vec::with_capacity(tensors.len());
    for t in &tensors {
        offset = align_up(offset, ALIGNMENT);
        offsets.push(offset);
        put_str(&mut out, &t.name);
        out.extend_from_slice(&(t.dims.len() as u32).to_le_bytes());
        for &d in &t.dims {
            out.extend_from_slice(&(d as u64).to_le_bytes());
        }
        out.extend_from_slice(&t.kind.to_le_bytes());
        out.extend_from_slice(&(offset as u64).to_le_bytes());
        offset += t.data.len();
    }
    let data_start = align_up(out.len(), ALIGNMENT);
    out.resize(data_start + offset, 0);
    for (t, off) in tensors.iter().zip(offsets) {
        out[data_start + off..data_start + off + t.data.len()].copy_from_slice(&t.data);
    }
    out
}

fn main() {
    let out_path = env::args().nth(1).expect("usage: make_qwen35_above_pack OUT.gguf");
    let gguf = build_gguf();
    let model = Model::parse(&gguf).expect("parse generated GGUF");
    let plan = CpuPlan::new(&model, &gguf).expect("build default CpuPlan");
    let total_packed = plan.total_matrix_packed_bytes();
    assert_eq!(plan.packed_bytes(), 0, "must NOT pack at default 64 MiB bound");
    assert!(gguf.len() > 64 << 20, "GGUF file itself should exceed 64 MiB");
    assert!(total_packed > 64 << 20, "F32 matrices must exceed 64 MiB");
    fs::write(&out_path, &gguf).expect("write GGUF");
    // The file by its name, size and SHA-256: its full path would name the folder it was written in.
    let name = Path::new(&out_path).file_name().map_or_else(|| out_path.clone(), |n| n.to_string_lossy().into_owned());
    println!(
        "wrote {} sha256={} gguf_bytes={} ({:.2} MiB) total_matrix_packed_bytes={} ({:.2} MiB) default_packed_bytes={} layers={} embd={} ff={}",
        name,
        neon_decode::sha256(&gguf),
        gguf.len(),
        gguf.len() as f64 / (1024.0 * 1024.0),
        total_packed,
        total_packed as f64 / (1024.0 * 1024.0),
        plan.packed_bytes(),
        LAYERS,
        EMBD,
        FF,
    );
}
