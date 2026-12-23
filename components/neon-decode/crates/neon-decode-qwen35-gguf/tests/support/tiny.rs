// SPDX-License-Identifier: Apache-2.0
//! Deterministic synthetic tiny `qwen35` GGUF fixture (std only).
//!
//! [`tiny`] is a complete GGUF v3 file for a miniature Qwen3.5 model:
//!
//! * 4 layers with `full_attention_interval = 4`: layers 0..=2 are
//!   recurrent gated-delta-net (GDN) layers, layer 3 is full GQA
//!   attention (so one file exercises both layer kinds);
//! * `embd = ff = 256`, `heads = 4`, `kv_heads = 2`, `head_dim =
//!   value_dim = 64`, partial MRoPE `rope_dim = 16` with sections
//!   `[3, 3, 2, 0]`, GDN `conv = 4`, `state = 32`, `rank = 8`
//!   (value heads), `groups = 4` (key/query heads), `inner = 256`,
//!   vocab 260, context 512;
//! * split tensor forms exactly as in the pinned real file
//!   (`attn_qkv.weight` + `attn_gate.weight`,
//!   `ssm_beta.weight` + `ssm_alpha.weight`, split
//!   `attn_q/k/v.weight` with query+gate fused per head inside
//!   `attn_q.weight`, plus a separate `output.weight`); the variants
//!   from [`tiny_with`] emit the fused forms with identical logical
//!   weights (see [`Opts`]);
//! * a 256-entry GPT-2 byte-BPE alphabet: token id `BYTE_OFFSET + b`
//!   is the single GPT-2 byte-encoder character for byte `b`
//!   ([`byte_char`]), preceded by four control tokens
//!   (`<|endoftext|>` = EOS id 0, `<|im_start|>` id 1, `<|im_end|>`
//!   id 2, `<|fim_pad|>` id 3). `tokenizer.ggml.merges` is present
//!   but empty, so encoding is one byte token per byte;
//! * [`TEMPLATE`], a minimal Jinja chat template;
//! * weights drawn once from a fixed-seed splitmix64 stream, encoded
//!   F32 except `token_embd.weight` in F16 (and optionally the
//!   beta/alpha projections in Q8_0, see [`Opts::q8_beta_alpha`]).
//!   Norm weights vary around 1, `ssm_a` values are negative
//!   (decay gates), so forward passes give finite, input-dependent,
//!   non-constant logits.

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

/// GDN key/query projection width (`GROUPS * STATE`).
pub const GDN_KEY_DIM: usize = GROUPS * STATE;
/// Width entering the GDN causal conv (`2 * GDN_KEY_DIM + INNER`).
pub const CONV_DIM: usize = 2 * GDN_KEY_DIM + INNER;
/// Full-attention query width (`HEADS * HEAD_DIM`).
pub const Q_DIM: usize = HEADS * HEAD_DIM;
/// Full-attention KV width (`KV_HEADS * HEAD_DIM`).
pub const KV_DIM: usize = KV_HEADS * HEAD_DIM;

/// First token id of the 256 byte tokens; byte `b` has id `BYTE_OFFSET + b`.
pub const BYTE_OFFSET: usize = 4;
pub const EOS_ID: u32 = 0;
pub const IM_START_ID: u32 = 1;
pub const IM_END_ID: u32 = 2;
pub const PAD_ID: u32 = 3;

const SPECIAL_TOKENS: [&str; 4] = ["<|endoftext|>", "<|im_start|>", "<|im_end|>", "<|fim_pad|>"];

/// Minimal Jinja chat template: render each message as
/// `<|im_start|>{role}\n{content}<|im_end|>\n`, then an assistant
/// generation prompt when `add_generation_prompt` is true.
pub const TEMPLATE: &str = "{% for message in messages %}<|im_start|>{{ message.role }}\n{{ message.content }}<|im_end|>\n{% endfor %}{% if add_generation_prompt %}<|im_start|>assistant\n{% endif %}";

/// GPT-2 byte-encoder character for `byte`: printable bytes map to
/// themselves (33..=126, 161..=172, 174..=255 as code points); every
/// other byte maps to code point 256 + (its rank among excluded bytes).
pub fn byte_char(byte: u8) -> char {
    let b = u32::from(byte);
    let printable = (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
    if printable {
        char::from_u32(b).expect("byte value is a valid char")
    } else {
        // Rank among excluded bytes, in increasing byte order.
        let mut rank = 0u32;
        for x in 0..b {
            let p = (33..=126).contains(&x) || (161..=172).contains(&x) || (174..=255).contains(&x);
            if !p {
                rank += 1;
            }
        }
        char::from_u32(256 + rank).expect("byte-encoder char is valid")
    }
}

/// The token string for byte `byte` (its GPT-2 byte-encoder character).
pub fn byte_token(byte: u8) -> String {
    byte_char(byte).to_string()
}

/// Token id of the byte token for `byte`.
pub fn byte_id(byte: u8) -> u32 {
    BYTE_OFFSET as u32 + u32::from(byte)
}

/// One byte-token id per input byte (the encoding is merge-free).
pub fn byte_ids(bytes: &[u8]) -> Vec<u32> {
    bytes.iter().map(|&b| byte_id(b)).collect()
}

/// Full 260-entry vocabulary: control tokens, then byte tokens in
/// byte order 0..=255.
pub fn tokens() -> Vec<String> {
    let mut out: Vec<String> = SPECIAL_TOKENS.iter().map(|s| s.to_string()).collect();
    for b in 0..=255u8 {
        out.push(byte_token(b));
    }
    assert_eq!(out.len(), VOCAB);
    out
}

/// Form/quantisation switches for [`tiny_with`]. The logical weights
/// are identical for every setting; only tensor names, grouping and
/// (for `q8_beta_alpha`) beta/alpha encoding change, so outputs of
/// two variants that differ only in form must match exactly.
#[derive(Clone, Copy, Debug, Default)]
pub struct Opts {
    /// Recurrent layers: fused `attn_qkv_gate.weight` (rows
    /// `[qkv rows; z rows]`) instead of split `attn_qkv.weight` +
    /// `attn_gate.weight`.
    pub fused_gdn_qkvz: bool,
    /// Recurrent layers: fused beta/alpha rows `[beta; alpha]` in one
    /// tensor instead of split `ssm_beta.weight`/`ssm_alpha.weight`.
    pub fused_beta_alpha: bool,
    /// Name the fused beta/alpha tensor `ssm_beta_alpha_cat.weight`
    /// (reference name) instead of `ssm_beta_alpha.weight`.
    pub beta_alpha_cat: bool,
    /// Full-attention layer: single `attn_qkv.weight` with rows
    /// `[query+gate interleaved per head; K rows; V rows]` instead of
    /// split `attn_q/attn_k/attn_v.weight`.
    pub fused_attn_qkv: bool,
    /// Full-attention layer (ignored when `fused_attn_qkv`): supply
    /// query-only `attn_q.weight` plus a separate
    /// `attn_gate.weight`, instead of query+gate fused per head
    /// inside `attn_q.weight`.
    pub attn_gate_split: bool,
    /// Omit `output.weight` so the LM head is tied to
    /// `token_embd.weight`.
    pub tied_output: bool,
    /// Encode beta/alpha projections (3 recurrent layers) as Q8_0
    /// like the pinned real file; everything else stays F32/F16.
    pub q8_beta_alpha: bool,
}

/// The default tiny model: split forms everywhere, separate output.
pub fn tiny() -> Vec<u8> {
    tiny_with(Opts::default())
}

/// All fused forms: `attn_qkv_gate.weight`, `ssm_beta_alpha_cat.weight`,
/// fused full-attention `attn_qkv.weight`; same logical weights as [`tiny`].
pub fn tiny_fused() -> Vec<u8> {
    tiny_with(Opts {
        fused_gdn_qkvz: true,
        fused_beta_alpha: true,
        beta_alpha_cat: true,
        fused_attn_qkv: true,
        ..Opts::default()
    })
}

/// Build a tiny model with the given form switches.
pub fn tiny_with(opts: Opts) -> Vec<u8> {
    let logical = Logical::generate();
    let mut tensors: Vec<TensorSpec> = Vec::new();
    tensors.push(matrix(
        "token_embd.weight",
        &logical.token_embd,
        VOCAB,
        EMBD,
        GGML_F16,
    ));
    tensors.push(vector("output_norm.weight", &logical.output_norm));
    if !opts.tied_output {
        tensors.push(matrix(
            "output.weight",
            &logical.output,
            VOCAB,
            EMBD,
            GGML_F32,
        ));
    }
    for (i, layer) in logical.layers.iter().enumerate() {
        let p = format!("blk.{i}");
        tensors.push(vector(&format!("{p}.attn_norm.weight"), &layer.attn_norm));
        tensors.push(vector(
            &format!("{p}.post_attention_norm.weight"),
            &layer.post_norm,
        ));
        if recurrent(i) {
            if opts.fused_gdn_qkvz {
                let mut rows = layer.gdn_qkv.clone();
                rows.extend_from_slice(&layer.gdn_z);
                tensors.push(matrix(
                    &format!("{p}.attn_qkv_gate.weight"),
                    &rows,
                    CONV_DIM + INNER,
                    EMBD,
                    GGML_F32,
                ));
            } else {
                tensors.push(matrix(
                    &format!("{p}.attn_qkv.weight"),
                    &layer.gdn_qkv,
                    CONV_DIM,
                    EMBD,
                    GGML_F32,
                ));
                tensors.push(matrix(
                    &format!("{p}.attn_gate.weight"),
                    &layer.gdn_z,
                    INNER,
                    EMBD,
                    GGML_F32,
                ));
            }
            // ssm_conv1d rows are channels, GGML dims [CONV, CONV_DIM].
            tensors.push(matrix(
                &format!("{p}.ssm_conv1d.weight"),
                &layer.conv1d,
                CONV_DIM,
                CONV,
                GGML_F32,
            ));
            tensors.push(vector(&format!("{p}.ssm_dt.bias"), &layer.dt));
            tensors.push(vector(&format!("{p}.ssm_a"), &layer.a));
            let ba_kind = if opts.q8_beta_alpha { GGML_Q8_0 } else { GGML_F32 };
            if opts.fused_beta_alpha {
                let name = if opts.beta_alpha_cat {
                    format!("{p}.ssm_beta_alpha_cat.weight")
                } else {
                    format!("{p}.ssm_beta_alpha.weight")
                };
                let mut rows = layer.beta.clone();
                rows.extend_from_slice(&layer.alpha);
                tensors.push(matrix(&name, &rows, 2 * RANK, EMBD, ba_kind));
            } else {
                tensors.push(matrix(
                    &format!("{p}.ssm_beta.weight"),
                    &layer.beta,
                    RANK,
                    EMBD,
                    ba_kind,
                ));
                tensors.push(matrix(
                    &format!("{p}.ssm_alpha.weight"),
                    &layer.alpha,
                    RANK,
                    EMBD,
                    ba_kind,
                ));
            }
            tensors.push(vector(&format!("{p}.ssm_norm.weight"), &layer.ssm_norm));
            tensors.push(matrix(
                &format!("{p}.ssm_out.weight"),
                &layer.ssm_out,
                EMBD,
                INNER,
                GGML_F32,
            ));
        } else {
            if opts.fused_attn_qkv {
                let mut rows = interleave_qgate(&layer.attn_q, &layer.attn_gate);
                rows.extend_from_slice(&layer.attn_k);
                rows.extend_from_slice(&layer.attn_v);
                tensors.push(matrix(
                    &format!("{p}.attn_qkv.weight"),
                    &rows,
                    2 * Q_DIM + 2 * KV_DIM,
                    EMBD,
                    GGML_F32,
                ));
            } else if opts.attn_gate_split {
                tensors.push(matrix(
                    &format!("{p}.attn_q.weight"),
                    &layer.attn_q,
                    Q_DIM,
                    EMBD,
                    GGML_F32,
                ));
                tensors.push(matrix(
                    &format!("{p}.attn_gate.weight"),
                    &layer.attn_gate,
                    Q_DIM,
                    EMBD,
                    GGML_F32,
                ));
            } else {
                tensors.push(matrix(
                    &format!("{p}.attn_q.weight"),
                    &interleave_qgate(&layer.attn_q, &layer.attn_gate),
                    2 * Q_DIM,
                    EMBD,
                    GGML_F32,
                ));
            }
            if !opts.fused_attn_qkv {
                tensors.push(matrix(
                    &format!("{p}.attn_k.weight"),
                    &layer.attn_k,
                    KV_DIM,
                    EMBD,
                    GGML_F32,
                ));
                tensors.push(matrix(
                    &format!("{p}.attn_v.weight"),
                    &layer.attn_v,
                    KV_DIM,
                    EMBD,
                    GGML_F32,
                ));
            }
            tensors.push(matrix(
                &format!("{p}.attn_output.weight"),
                &layer.attn_output,
                EMBD,
                Q_DIM,
                GGML_F32,
            ));
            tensors.push(vector(&format!("{p}.attn_q_norm.weight"), &layer.q_norm));
            tensors.push(vector(&format!("{p}.attn_k_norm.weight"), &layer.k_norm));
        }
        tensors.push(matrix(
            &format!("{p}.ffn_gate.weight"),
            &layer.ffn_gate,
            FF,
            EMBD,
            GGML_F32,
        ));
        tensors.push(matrix(
            &format!("{p}.ffn_up.weight"),
            &layer.ffn_up,
            FF,
            EMBD,
            GGML_F32,
        ));
        tensors.push(matrix(
            &format!("{p}.ffn_down.weight"),
            &layer.ffn_down,
            EMBD,
            FF,
            GGML_F32,
        ));
    }
    assemble(&tensors)
}

/// Two logically identical models: a packed mixture like Recipe G and
/// the same data expanded to F32 for comparison. K-block codes come from
/// a deterministic byte stream; the scales keep projections near unit RMS.
pub fn mixed() -> (Vec<u8>, Vec<u8>) {
    use neon_decode_qwen35_gguf::{dequant, row_bytes, Model};
    let source = tiny_with(Opts { q8_beta_alpha: true, ..Opts::default() });
    let model = Model::parse(&source).unwrap();
    let mut rng = Rng(0xa102_b047);
    let mut raw = Vec::new();
    let mut plain = Vec::new();
    for (name, t) in model.tensors {
        let mut kind = t.kind;
        let mut bytes = source[t.offset..t.offset + t.len].to_vec();
        if t.dims.len() == 2 && t.dims[0] == 256 && kind != GGML_Q8_0 {
            kind = if name.ends_with("ffn_down.weight") || name.ends_with("attn_v.weight")
                || name == "output.weight" { 14 }
                else if name.ends_with("attn_qkv.weight") || name.ends_with("ssm_out.weight") { 13 }
                else if name == "blk.0.ffn_up.weight" { 30 }
                else if name == "blk.0.ffn_gate.weight" { 1 }
                else { 12 };
            if kind == 1 || kind == 30 {
                let mut values = vec![0.; t.dims.iter().product()];
                dequant(t.kind, &bytes, &mut values).unwrap();
                bytes = if kind == 1 { encode_f16(&values) } else {
                    values.iter().flat_map(|v| ((v.to_bits() >> 16) as u16).to_le_bytes()).collect()
                };
            } else {
                let rb = row_bytes(kind, 256).unwrap();
                bytes.resize(rb*t.dims[1], 0);
                for b in bytes.chunks_exact_mut(rb) {
                    for code in b.iter_mut() { *code = (rng.next_u64() >> 56) as u8; }
                    if kind == 14 {
                        b[192..208].fill(1);
                        b[208..210].copy_from_slice(&f32_to_f16(1./256.).to_le_bytes());
                    } else {
                        let bits = f32_to_f16(if kind == 12 { 1./64. } else { 1./128. }).to_le_bytes();
                        b[..2].copy_from_slice(&bits);
                        b[2..4].copy_from_slice(&bits);
                        b[4..8].fill(1);
                        // scale=1, min=8 (Q4) or 16 (Q5) on all eight subblocks.
                        b[8..12].fill(if kind == 12 { 8 } else { 16 | 64 });
                        b[12..16].fill(if kind == 12 { 1 | 128 } else { 1 });
                    }
                }
            }
        }
        let mut values = vec![0.; t.dims.iter().product()];
        dequant(kind, &bytes, &mut values).unwrap();
        plain.push(TensorSpec { name: name.clone(), dims: t.dims.clone(), kind: GGML_F32, data: encode_f32(&values) });
        raw.push(TensorSpec { name, dims: t.dims, kind, data: bytes });
    }
    (assemble(&raw), assemble(&plain))
}

fn recurrent(i: usize) -> bool {
    (i + 1) % INTERVAL != 0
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

struct LogicalLayer {
    attn_norm: Vec<f32>,
    post_norm: Vec<f32>,
    // Recurrent (GDN) logical weights.
    gdn_qkv: Vec<f32>,
    gdn_z: Vec<f32>,
    conv1d: Vec<f32>,
    dt: Vec<f32>,
    a: Vec<f32>,
    beta: Vec<f32>,
    alpha: Vec<f32>,
    ssm_norm: Vec<f32>,
    ssm_out: Vec<f32>,
    // Full-attention logical weights.
    attn_q: Vec<f32>,
    attn_gate: Vec<f32>,
    attn_k: Vec<f32>,
    attn_v: Vec<f32>,
    attn_output: Vec<f32>,
    q_norm: Vec<f32>,
    k_norm: Vec<f32>,
    // FFN.
    ffn_gate: Vec<f32>,
    ffn_up: Vec<f32>,
    ffn_down: Vec<f32>,
}

struct Logical {
    token_embd: Vec<f32>,
    output_norm: Vec<f32>,
    output: Vec<f32>,
    layers: Vec<LogicalLayer>,
}

impl Logical {
    fn generate() -> Logical {
        let mut rng = Rng(0x51AB_C0DE_5EED_0001);
        let token_embd = rng.matrix(VOCAB * EMBD, 0.4);
        let output_norm = rng.norm_weights(EMBD);
        let output = rng.matrix(VOCAB * EMBD, 0.06);
        let mut layers = Vec::with_capacity(LAYERS);
        for _ in 0..LAYERS {
            // Fixed draw order for every layer, independent of Opts:
            // norms, recurrent block, full-attention block, FFN.
            let attn_norm = rng.norm_weights(EMBD);
            let post_norm = rng.norm_weights(EMBD);
            let gdn_qkv = rng.matrix(CONV_DIM * EMBD, bound(EMBD));
            let gdn_z = rng.matrix(INNER * EMBD, bound(EMBD));
            let conv1d = rng.matrix(CONV_DIM * CONV, 0.35);
            let dt: Vec<f32> = (0..RANK).map(|_| rng.uniform(-1.5, 0.5)).collect();
            // ssm_a stores negative decay magnitudes (the reference
            // graph multiplies softplus(alpha+dt) by ssm_a directly).
            let a: Vec<f32> = (0..RANK).map(|_| rng.uniform(-1.0, -0.2)).collect();
            let beta = rng.matrix(RANK * EMBD, bound(EMBD));
            let alpha = rng.matrix(RANK * EMBD, bound(EMBD));
            let ssm_norm = rng.norm_weights(STATE);
            let ssm_out = rng.matrix(EMBD * INNER, bound(INNER));
            let attn_q = rng.matrix(Q_DIM * EMBD, bound(EMBD));
            let attn_gate = rng.matrix(Q_DIM * EMBD, bound(EMBD));
            let attn_k = rng.matrix(KV_DIM * EMBD, bound(EMBD));
            let attn_v = rng.matrix(KV_DIM * EMBD, bound(EMBD));
            let attn_output = rng.matrix(EMBD * Q_DIM, bound(Q_DIM));
            let q_norm = rng.norm_weights(HEAD_DIM);
            let k_norm = rng.norm_weights(HEAD_DIM);
            let ffn_gate = rng.matrix(FF * EMBD, bound(EMBD));
            let ffn_up = rng.matrix(FF * EMBD, bound(EMBD));
            let ffn_down = rng.matrix(EMBD * FF, bound(FF));
            layers.push(LogicalLayer {
                attn_norm,
                post_norm,
                gdn_qkv,
                gdn_z,
                conv1d,
                dt,
                a,
                beta,
                alpha,
                ssm_norm,
                ssm_out,
                attn_q,
                attn_gate,
                attn_k,
                attn_v,
                attn_output,
                q_norm,
                k_norm,
                ffn_gate,
                ffn_up,
                ffn_down,
            });
        }
        Logical {
            token_embd,
            output_norm,
            output,
            layers,
        }
    }
}

/// Uniform bound giving projection outputs of order unit magnitude.
fn bound(fan_in: usize) -> f32 {
    (2.0 / (fan_in as f32).sqrt()) as f32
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

    /// Uniform in [-1, 1) from the top 53 bits.
    fn uniform_pm1(&mut self) -> f32 {
        ((self.next_u64() >> 11) as f64 / 9007199254740992.0 * 2.0 - 1.0) as f32
    }

    fn uniform(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.uniform_pm1() * 0.5 + 0.5) * (hi - lo)
    }

    fn matrix(&mut self, n: usize, b: f32) -> Vec<f32> {
        (0..n).map(|_| self.uniform_pm1() * b).collect()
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

struct TensorSpec {
    name: String,
    dims: Vec<usize>,
    kind: u32,
    data: Vec<u8>,
}

fn vector(name: &str, values: &[f32]) -> TensorSpec {
    TensorSpec {
        name: name.to_string(),
        dims: vec![values.len()],
        kind: GGML_F32,
        data: encode_f32(values),
    }
}

/// Matrix stored row-major `[rows][cols]`; GGML dims are `[cols, rows]`.
fn matrix(name: &str, values: &[f32], rows: usize, cols: usize, kind: u32) -> TensorSpec {
    assert_eq!(values.len(), rows * cols, "{name} logical size");
    let data = match kind {
        GGML_F32 => encode_f32(values),
        GGML_F16 => encode_f16(values),
        GGML_Q8_0 => encode_q8_0(values, cols),
        _ => unreachable!("fixture kinds"),
    };
    TensorSpec {
        name: name.to_string(),
        dims: vec![cols, rows],
        kind,
        data,
    }
}

fn encode_f32(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn encode_f16(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 2);
    for &v in values {
        out.extend_from_slice(&f32_to_f16(v).to_le_bytes());
    }
    out
}

/// Q8_0: one f16 scale plus 32 i8 codes per block of 32, per row.
fn encode_q8_0(values: &[f32], cols: usize) -> Vec<u8> {
    assert!(cols % 32 == 0);
    let mut out = Vec::new();
    for row in values.chunks_exact(cols) {
        for block in row.chunks_exact(32) {
            let max = block.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
            let scale = max / 127.0;
            out.extend_from_slice(&f32_to_f16(scale).to_le_bytes());
            for &v in block {
                let q = if scale == 0.0 {
                    0.0
                } else {
                    (v / scale).round().clamp(-127.0, 127.0)
                };
                out.push(q as i8 as u8);
            }
        }
    }
    out
}

/// Round-to-nearest-even f32 -> f16 (fixture-local; std-only builder).
fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x007F_FFFF;
    if exp == 0xFF {
        return if frac == 0 {
            sign | 0x7C00
        } else {
            sign | 0x7C00 | 0x0200 | ((frac >> 13) as u16 & 0x01FF)
        };
    }
    if exp == 0 {
        return sign;
    }
    let e = exp - 127;
    if e > 15 {
        return sign | 0x7C00;
    }
    if e >= -14 {
        let lsb = (frac >> 13) & 1;
        let mut man = frac + 0x0FFF + lsb;
        let mut ee = e;
        if man & 0x0080_0000 != 0 {
            man &= 0x007F_FFFF;
            ee += 1;
        }
        if ee > 15 {
            return sign | 0x7C00;
        }
        return sign | (((ee + 15) as u16) << 10) | ((man >> 13) as u16);
    }
    if e < -25 {
        return sign;
    }
    let shift = (-(e + 1)) as u32;
    let sig = frac | 0x0080_0000;
    let mut q = sig >> shift;
    let rem = sig & ((1u32 << shift) - 1);
    let half = 1u32 << (shift - 1);
    if rem > half || (rem == half && q & 1 != 0) {
        q += 1;
    }
    sign | q as u16
}

fn align_up(v: usize, alignment: usize) -> usize {
    (v + alignment - 1) / alignment * alignment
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
    fn new() -> Kv {
        Kv { buf: Vec::new(), count: 0 }
    }
    fn key(&mut self, name: &str) {
        put_str(&mut self.buf, name);
        self.count += 1;
    }
    fn u32(&mut self, name: &str, v: u32) {
        self.key(name);
        self.buf.extend_from_slice(&4u32.to_le_bytes()); // META_UINT32
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, name: &str, v: f32) {
        self.key(name);
        self.buf.extend_from_slice(&6u32.to_le_bytes()); // META_FLOAT32
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn boolean(&mut self, name: &str, v: bool) {
        self.key(name);
        self.buf.extend_from_slice(&7u32.to_le_bytes()); // META_BOOL
        self.buf.push(u8::from(v));
    }
    fn string(&mut self, name: &str, v: &str) {
        self.key(name);
        self.buf.extend_from_slice(&8u32.to_le_bytes()); // META_STRING
        put_str(&mut self.buf, v);
    }
    fn str_array(&mut self, name: &str, values: &[String]) {
        self.key(name);
        self.buf.extend_from_slice(&9u32.to_le_bytes()); // META_ARRAY
        self.buf.extend_from_slice(&8u32.to_le_bytes()); // elem STRING
        self.buf.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for v in values {
            put_str(&mut self.buf, v);
        }
    }
    fn u32_array(&mut self, name: &str, values: &[u32]) {
        self.key(name);
        self.buf.extend_from_slice(&9u32.to_le_bytes());
        self.buf.extend_from_slice(&4u32.to_le_bytes()); // elem UINT32
        self.buf.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for &v in values {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
    }
    fn i32_array(&mut self, name: &str, values: &[i32]) {
        self.key(name);
        self.buf.extend_from_slice(&9u32.to_le_bytes());
        self.buf.extend_from_slice(&5u32.to_le_bytes()); // elem INT32
        self.buf.extend_from_slice(&(values.len() as u64).to_le_bytes());
        for &v in values {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
    }
}

fn metadata() -> Kv {
    let mut kv = Kv::new();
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
    kv.u32_array("qwen35.rope.dimension_sections", &SECTIONS.map(|s| s as u32));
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
    types.extend(vec![6i32; 256]);
    kv.i32_array("tokenizer.ggml.token_type", &types);
    kv.str_array("tokenizer.ggml.merges", &[]);
    kv.u32("tokenizer.ggml.eos_token_id", EOS_ID);
    kv.u32("tokenizer.ggml.bos_token_id", EOS_ID);
    kv.u32("tokenizer.ggml.padding_token_id", PAD_ID);
    kv.boolean("tokenizer.ggml.add_bos_token", false);
    kv.boolean("tokenizer.ggml.add_eos_token", false);
    kv.string("tokenizer.chat_template", TEMPLATE);
    kv
}

fn assemble(tensors: &[TensorSpec]) -> Vec<u8> {
    let kv = metadata();
    // Tensor-info block first (offsets are relative to data start).
    let mut infos_len = 0usize;
    for t in tensors {
        infos_len += 8 + t.name.len() + 4 + 8 * t.dims.len() + 4 + 8;
    }
    let header_len = 4 + 4 + 8 + 8;
    let data_start = align_up(header_len + kv.buf.len() + infos_len, ALIGNMENT);
    let mut offsets = Vec::with_capacity(tensors.len());
    let mut rel = 0usize;
    for t in tensors {
        rel = align_up(rel, ALIGNMENT);
        offsets.push(rel as u64);
        rel += t.data.len();
    }
    let mut out = Vec::with_capacity(data_start + rel + ALIGNMENT);
    out.extend_from_slice(b"GGUF");
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(tensors.len() as u64).to_le_bytes());
    out.extend_from_slice(&kv.count.to_le_bytes());
    out.extend_from_slice(&kv.buf);
    for (t, &off) in tensors.iter().zip(&offsets) {
        put_str(&mut out, &t.name);
        out.extend_from_slice(&(t.dims.len() as u32).to_le_bytes());
        for &d in &t.dims {
            out.extend_from_slice(&(d as u64).to_le_bytes());
        }
        out.extend_from_slice(&t.kind.to_le_bytes());
        out.extend_from_slice(&off.to_le_bytes());
    }
    assert_eq!(out.len(), header_len + kv.buf.len() + infos_len);
    out.resize(data_start, 0);
    for t in tensors {
        out.resize(data_start + align_up(out.len() - data_start, ALIGNMENT), 0);
        out.extend_from_slice(&t.data);
    }
    out.resize(align_up(out.len(), ALIGNMENT), 0);
    out
}
