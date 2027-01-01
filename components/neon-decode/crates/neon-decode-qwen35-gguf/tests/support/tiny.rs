// SPDX-License-Identifier: Apache-2.0
//! Deterministic GGUF v3 fixture shared by tests and the startup parity check.
//! The four-layer model has three GDN blocks, one full GQA block, and a
//! merge-free GPT-2 byte alphabet following four control tokens. Split and
//! fused models encode identical logical weights from a fixed SplitMix64 stream.

use neon_decode_qwen35_gguf::f32_to_f16;

pub const LAYERS: usize = 4;
pub const EMBD: usize = 256;
pub const FF: usize = 256;
pub const HEADS: usize = 4;
pub const KV_HEADS: usize = 2;
pub const HEAD_DIM: usize = 64;
pub const VALUE_DIM: usize = 64;
pub const INTERVAL: usize = 4;
pub const ROPE_DIM: usize = 16;
pub const SECTIONS: [usize; 4] = [3, 3, 2, 0];
pub const CONV: usize = 4;
pub const STATE: usize = 32;
pub const RANK: usize = 8;
pub const GROUPS: usize = 4;
pub const INNER: usize = RANK * STATE;
pub const VOCAB: usize = 260;
pub const CONTEXT: usize = 512;
pub const EPS: f32 = 1e-6;
pub const FREQ_BASE: f32 = 10_000_000.0;

pub const GDN_KEY_DIM: usize = GROUPS * STATE;
pub const CONV_DIM: usize = 2 * GDN_KEY_DIM + INNER;
pub const Q_DIM: usize = HEADS * HEAD_DIM;
pub const KV_DIM: usize = KV_HEADS * HEAD_DIM;

/// First token id of the 256 byte tokens; byte `b` has id `BYTE_OFFSET + b`.
pub const BYTE_OFFSET: usize = 4;
pub const EOS_ID: u32 = 0;
pub const IM_START_ID: u32 = 1;
pub const IM_END_ID: u32 = 2;
pub const PAD_ID: u32 = 3;

const SPECIAL_TOKENS: [&str; 4] = ["<|endoftext|>", "<|im_start|>", "<|im_end|>", "<|fim_pad|>"];

pub const TEMPLATE: &str = "{% for message in messages %}<|im_start|>{{ message.role }}\n{{ message.content }}<|im_end|>\n{% endfor %}{% if add_generation_prompt %}<|im_start|>assistant\n{% endif %}";

/// GPT-2 byte-encoder character for `byte`: printable bytes map to
/// themselves (33..=126, 161..=172, 174..=255 as code points); every
/// other byte maps to code point 256 + (its rank among excluded bytes).
pub fn byte_char(byte: u8) -> char {
    let printable = |b| matches!(b, 33..=126 | 161..=172 | 174..=255);
    if printable(byte) {
        char::from(byte)
    } else {
        let rank = (0..byte).filter(|&b| !printable(b)).count() as u32;
        char::from_u32(256 + rank).unwrap()
    }
}

pub fn byte_token(byte: u8) -> String {
    byte_char(byte).to_string()
}

pub fn byte_id(byte: u8) -> u32 {
    BYTE_OFFSET as u32 + u32::from(byte)
}

pub fn byte_ids(bytes: &[u8]) -> Vec<u32> {
    bytes.iter().map(|&b| byte_id(b)).collect()
}

pub fn tokens() -> Vec<String> {
    SPECIAL_TOKENS
        .iter()
        .map(|s| s.to_string())
        .chain((0..=255).map(byte_token))
        .collect()
}

/// Fusion preserves logical weights. Q8 changes the precision of beta/alpha.
#[derive(Clone, Copy, Debug, Default)]
pub struct Opts {
    pub fused_gdn_qkvz: bool,
    pub fused_beta_alpha: bool,
    pub beta_alpha_cat: bool,
    pub fused_attn_qkv: bool,
    /// Only applies to split Q/K/V; fused QKV interleaves query and gate by head.
    pub attn_gate_split: bool,
    pub tied_output: bool,
    pub q8_beta_alpha: bool,
}

pub fn tiny() -> Vec<u8> {
    tiny_with(Opts::default())
}

pub fn tiny_fused() -> Vec<u8> {
    tiny_with(Opts {
        fused_gdn_qkvz: true,
        fused_beta_alpha: true,
        beta_alpha_cat: true,
        fused_attn_qkv: true,
        ..Opts::default()
    })
}

pub fn tiny_with(opts: Opts) -> Vec<u8> {
    assemble(metadata(), &weights(opts))
}

fn weights(opts: Opts) -> Vec<TensorSpec> {
    let mut rng = Rng(0x51AB_C0DE_5EED_0001);
    let mut tensors = Vec::new();
    let mut put = |name: &str, dims: &[usize], kind, values: Vec<f32>| {
        assert_eq!(values.len(), dims.iter().product::<usize>(), "{name}");
        let data = match kind {
            GGML_F32 => encode_f32(&values),
            GGML_F16 => encode_f16(&values),
            GGML_Q8_0 => encode_q8_0(&values, dims[0]),
            _ => unreachable!("fixture kinds"),
        };
        tensors.push(TensorSpec {
            name: name.into(),
            dims: dims.into(),
            kind,
            data,
        });
    };
    let embedding = rng.matrix(VOCAB * EMBD, 0.4);
    put("token_embd.weight", &[EMBD, VOCAB], GGML_F16, embedding());
    let norm = rng.norm_weights(EMBD);
    put("output_norm.weight", &[EMBD], GGML_F32, norm);
    let output = rng.matrix(VOCAB * EMBD, 0.06);
    if !opts.tied_output {
        put("output.weight", &[EMBD, VOCAB], GGML_F32, output());
    }

    for i in 0..LAYERS {
        let mut tensor = |leaf: &str, dims: &[usize], kind, values| {
            put(&format!("blk.{i}.{leaf}"), dims, kind, values)
        };
        for leaf in ["attn_norm.weight", "post_attention_norm.weight"] {
            tensor(leaf, &[EMBD], GGML_F32, rng.norm_weights(EMBD));
        }

        // SplitMix reserves both blocks for every layer in the recorded order.
        // Materialize only the matrices the selected graph will use.
        let qkv = rng.projection(CONV_DIM, EMBD);
        let z = rng.projection(INNER, EMBD);
        let conv = rng.matrix(CONV_DIM * CONV, 0.35);
        let dt = (0..RANK).map(|_| rng.uniform(-1.5, 0.5)).collect();
        let decay = (0..RANK).map(|_| rng.uniform(-1.0, -0.2)).collect();
        let beta = rng.projection(RANK, EMBD);
        let alpha = rng.projection(RANK, EMBD);
        let norm = rng.norm_weights(STATE);
        let out = rng.projection(EMBD, INNER);
        let q = rng.projection(Q_DIM, EMBD);
        let gate = rng.projection(Q_DIM, EMBD);
        let k = rng.projection(KV_DIM, EMBD);
        let v = rng.projection(KV_DIM, EMBD);
        let attn_out = rng.projection(EMBD, Q_DIM);
        let q_norm = rng.norm_weights(HEAD_DIM);
        let k_norm = rng.norm_weights(HEAD_DIM);

        if (i + 1) % INTERVAL != 0 {
            if opts.fused_gdn_qkvz {
                let mut rows = qkv();
                rows.extend(z());
                let dims = [EMBD, CONV_DIM + INNER];
                tensor("attn_qkv_gate.weight", &dims, GGML_F32, rows);
            } else {
                tensor("attn_qkv.weight", &[EMBD, CONV_DIM], GGML_F32, qkv());
                tensor("attn_gate.weight", &[EMBD, INNER], GGML_F32, z());
            }
            tensor("ssm_conv1d.weight", &[CONV, CONV_DIM], GGML_F32, conv());
            tensor("ssm_dt.bias", &[RANK], GGML_F32, dt);
            tensor("ssm_a", &[RANK], GGML_F32, decay);
            let kind = if opts.q8_beta_alpha {
                GGML_Q8_0
            } else {
                GGML_F32
            };
            if opts.fused_beta_alpha {
                let name = if opts.beta_alpha_cat {
                    "ssm_beta_alpha_cat.weight"
                } else {
                    "ssm_beta_alpha.weight"
                };
                let mut rows = beta();
                rows.extend(alpha());
                tensor(name, &[EMBD, 2 * RANK], kind, rows);
            } else {
                tensor("ssm_beta.weight", &[EMBD, RANK], kind, beta());
                tensor("ssm_alpha.weight", &[EMBD, RANK], kind, alpha());
            }
            tensor("ssm_norm.weight", &[STATE], GGML_F32, norm);
            tensor("ssm_out.weight", &[INNER, EMBD], GGML_F32, out());
        } else {
            let (q, gate) = (q(), gate());
            if opts.fused_attn_qkv {
                let mut rows = interleave_qgate(&q, &gate);
                rows.extend(k());
                rows.extend(v());
                let dims = [EMBD, 2 * Q_DIM + 2 * KV_DIM];
                tensor("attn_qkv.weight", &dims, GGML_F32, rows);
            } else {
                if opts.attn_gate_split {
                    tensor("attn_q.weight", &[EMBD, Q_DIM], GGML_F32, q);
                    tensor("attn_gate.weight", &[EMBD, Q_DIM], GGML_F32, gate);
                } else {
                    let rows = interleave_qgate(&q, &gate);
                    tensor("attn_q.weight", &[EMBD, 2 * Q_DIM], GGML_F32, rows);
                }
                tensor("attn_k.weight", &[EMBD, KV_DIM], GGML_F32, k());
                tensor("attn_v.weight", &[EMBD, KV_DIM], GGML_F32, v());
            }
            tensor("attn_output.weight", &[Q_DIM, EMBD], GGML_F32, attn_out());
            tensor("attn_q_norm.weight", &[HEAD_DIM], GGML_F32, q_norm);
            tensor("attn_k_norm.weight", &[HEAD_DIM], GGML_F32, k_norm);
        }
        for (name, cols, rows) in [
            ("ffn_gate.weight", EMBD, FF),
            ("ffn_up.weight", EMBD, FF),
            ("ffn_down.weight", FF, EMBD),
        ] {
            let values = rng.projection(rows, cols);
            tensor(name, &[cols, rows], GGML_F32, values());
        }
    }
    tensors
}

/// Recipe G-like packed tensors and their identical F32 expansion.
pub fn mixed() -> (Vec<u8>, Vec<u8>) {
    let mut raw = weights(Opts {
        q8_beta_alpha: true,
        ..Opts::default()
    });
    // The reference assigns the random codes in GGUF tensor-name order.
    raw.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let mut rng = Rng(0xa102_b047);
    for t in &mut raw {
        if let [256, rows] = t.dims[..] {
            if t.kind != GGML_Q8_0 {
                t.mix(&mut rng, rows);
            }
        }
    }
    let packed = assemble(metadata(), &raw);
    for t in &mut raw {
        if t.kind != GGML_F32 {
            t.data = encode_f32(&t.values());
            t.kind = GGML_F32;
        }
    }
    (packed, assemble(metadata(), &raw))
}

impl TensorSpec {
    fn values(&self) -> Vec<f32> {
        let mut values = vec![0.; self.dims.iter().product()];
        neon_decode_qwen35_gguf::dequant(self.kind, &self.data, &mut values).unwrap();
        values
    }

    fn mix(&mut self, rng: &mut Rng, rows: usize) {
        let name = self.name.as_str();
        let kind = match name {
            "blk.0.ffn_gate.weight" => GGML_F16,
            "blk.0.ffn_up.weight" => 30,
            "output.weight" => 14,
            _ if name.ends_with("ffn_down.weight") || name.ends_with("attn_v.weight") => 14,
            _ if name.ends_with("attn_qkv.weight") || name.ends_with("ssm_out.weight") => 13,
            _ => 12,
        };
        self.data = match kind {
            GGML_F16 => encode_f16(&self.values()),
            30 => self
                .values()
                .iter()
                .flat_map(|v| ((v.to_bits() >> 16) as u16).to_le_bytes())
                .collect(),
            _ => {
                let stride = neon_decode_qwen35_gguf::row_bytes(kind, 256).unwrap();
                let mut bytes = vec![0; stride * rows];
                for row in bytes.chunks_exact_mut(stride) {
                    for byte in row.iter_mut() {
                        *byte = (rng.next_u64() >> 56) as u8;
                    }
                    if kind == 14 {
                        row[192..208].fill(1);
                        row[208..210].copy_from_slice(&f32_to_f16(1. / 256.).to_le_bytes());
                    } else {
                        // Scale 1, minimum 8 (Q4) or 16 (Q5) on every subblock.
                        let bits = f32_to_f16(if kind == 12 { 1. / 64. } else { 1. / 128. });
                        row[..2].copy_from_slice(&bits.to_le_bytes());
                        row[2..4].copy_from_slice(&bits.to_le_bytes());
                        row[4..8].fill(1);
                        row[8..12].fill(if kind == 12 { 8 } else { 16 | 64 });
                        row[12..16].fill(if kind == 12 { 1 | 128 } else { 1 });
                    }
                }
                bytes
            }
        };
        self.kind = kind;
    }
}

/// Rows of query+gate fused per head: for each head, its HEAD_DIM
/// query rows followed by its HEAD_DIM gate rows.
fn interleave_qgate(q: &[f32], gate: &[f32]) -> Vec<f32> {
    assert_eq!(q.len(), Q_DIM * EMBD);
    assert_eq!(gate.len(), Q_DIM * EMBD);
    let mut out = Vec::with_capacity(q.len() + gate.len());
    for h in 0..HEADS {
        out.extend_from_slice(&q[h * HEAD_DIM * EMBD..(h + 1) * HEAD_DIM * EMBD]);
        out.extend_from_slice(&gate[h * HEAD_DIM * EMBD..(h + 1) * HEAD_DIM * EMBD]);
    }
    out
}

pub(super) struct Rng(pub(super) u64);

impl Rng {
    const STEP: u64 = 0x9E37_79B9_7F4A_7C15;

    pub(super) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(Self::STEP);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [-1, 1) from the top 53 bits.
    fn uniform_pm1(&mut self) -> f32 {
        ((self.next_u64() >> 11) as f64 / 9007199254740992.0 * 2.0 - 1.0) as f32
    }

    fn uniform(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.uniform_pm1() * 0.5 + 0.5) * (hi - lo)
    }

    fn matrix(&mut self, n: usize, b: f32) -> impl FnOnce() -> Vec<f32> {
        let mut start = Self(self.0);
        self.0 = self.0.wrapping_add(Self::STEP.wrapping_mul(n as u64));
        move || (0..n).map(|_| start.uniform_pm1() * b).collect()
    }

    fn projection(&mut self, rows: usize, cols: usize) -> impl FnOnce() -> Vec<f32> {
        self.matrix(rows * cols, 2.0 / (cols as f32).sqrt())
    }

    fn norm_weights(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.uniform(0.8, 1.2)).collect()
    }
}

// GGUF tensor kinds used by this fixture.
const GGML_F32: u32 = 0;
const GGML_F16: u32 = 1;
const GGML_Q8_0: u32 = 8;
const ALIGNMENT: usize = 32;

pub(super) struct TensorSpec {
    pub(super) name: String,
    pub(super) dims: Vec<usize>,
    pub(super) kind: u32,
    pub(super) data: Vec<u8>,
}

fn encode_f32(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn encode_f16(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|&v| f32_to_f16(v).to_le_bytes())
        .collect()
}

fn encode_q8_0(values: &[f32], cols: usize) -> Vec<u8> {
    assert!(cols % 32 == 0);
    let mut out = Vec::with_capacity(values.len() / 32 * 34);
    for block in values.chunks_exact(32) {
        let scale = block.iter().fold(0f32, |m, &v| m.max(v.abs())) / 127.;
        out.extend(f32_to_f16(scale).to_le_bytes());
        out.extend(block.iter().map(|&v| {
            if scale == 0. {
                0
            } else {
                (v / scale).round().clamp(-127., 127.) as i8 as u8
            }
        }));
    }
    out
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u64).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

#[derive(Default)]
pub(super) struct Kv {
    buf: Vec<u8>,
    count: u64,
}

impl Kv {
    fn key(&mut self, name: &str, kind: u32) {
        put_str(&mut self.buf, name);
        self.buf.extend_from_slice(&kind.to_le_bytes());
        self.count += 1;
    }

    fn array(&mut self, name: &str, element: u32, len: usize) {
        self.key(name, 9);
        self.buf.extend_from_slice(&element.to_le_bytes());
        self.buf.extend_from_slice(&(len as u64).to_le_bytes());
    }

    pub(super) fn u32(&mut self, name: &str, v: u32) {
        self.key(name, 4);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub(super) fn f32(&mut self, name: &str, v: f32) {
        self.key(name, 6);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn boolean(&mut self, name: &str, v: bool) {
        self.key(name, 7);
        self.buf.push(u8::from(v));
    }

    pub(super) fn string(&mut self, name: &str, v: &str) {
        self.key(name, 8);
        put_str(&mut self.buf, v);
    }

    pub(super) fn str_array(&mut self, name: &str, values: &[impl AsRef<str>]) {
        self.array(name, 8, values.len());
        for v in values {
            put_str(&mut self.buf, v.as_ref());
        }
    }

    pub(super) fn u32_array(&mut self, name: &str, values: &[u32]) {
        self.array(name, 4, values.len());
        self.buf.extend(values.iter().flat_map(|v| v.to_le_bytes()));
    }

    pub(super) fn i32_array(&mut self, name: &str, values: &[i32]) {
        self.array(name, 5, values.len());
        self.buf.extend(values.iter().flat_map(|v| v.to_le_bytes()));
    }
}

fn metadata() -> Kv {
    let mut kv = Kv::default();
    kv.string("general.architecture", "qwen35");
    kv.string("general.name", "tiny-qwen35");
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
    kv.u32_array(
        "qwen35.rope.dimension_sections",
        &SECTIONS.map(|s| s as u32),
    );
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
    // Token types: CONTROL=3 for specials, BYTE=6 for byte tokens.
    let mut types = vec![3i32; BYTE_OFFSET];
    types.resize(VOCAB, 6);
    kv.i32_array("tokenizer.ggml.token_type", &types);
    kv.str_array("tokenizer.ggml.merges", &[] as &[&str]);
    kv.u32("tokenizer.ggml.eos_token_id", EOS_ID);
    kv.u32("tokenizer.ggml.bos_token_id", EOS_ID);
    kv.u32("tokenizer.ggml.padding_token_id", PAD_ID);
    kv.boolean("tokenizer.ggml.add_bos_token", false);
    kv.boolean("tokenizer.ggml.add_eos_token", false);
    kv.string("tokenizer.chat_template", TEMPLATE);
    kv
}

pub(super) fn assemble(kv: Kv, tensors: &[TensorSpec]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GGUF");
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(tensors.len() as u64).to_le_bytes());
    out.extend_from_slice(&kv.count.to_le_bytes());
    out.extend_from_slice(&kv.buf);
    let mut offset = 0usize;
    for t in tensors {
        put_str(&mut out, &t.name);
        out.extend_from_slice(&(t.dims.len() as u32).to_le_bytes());
        for &d in &t.dims {
            out.extend_from_slice(&(d as u64).to_le_bytes());
        }
        out.extend_from_slice(&t.kind.to_le_bytes());
        out.extend_from_slice(&(offset as u64).to_le_bytes());
        offset += t.data.len().next_multiple_of(ALIGNMENT);
    }
    out.reserve(offset + ALIGNMENT);
    out.resize(out.len().next_multiple_of(ALIGNMENT), 0);
    for t in tensors {
        out.extend_from_slice(&t.data);
        out.resize(out.len().next_multiple_of(ALIGNMENT), 0);
    }
    out
}

#[cfg(test)]
pub(super) fn record_sequences() -> Vec<Vec<u32>> {
    vec![
        vec![byte_id(b'A')],
        byte_ids(b"hello"),
        byte_ids(b"hello world"),
        [vec![IM_START_ID], byte_ids(b"user"), vec![IM_END_ID]].concat(),
        (0..17u32).map(|i| (i * 37 + 11) % VOCAB as u32).collect(),
    ]
}
