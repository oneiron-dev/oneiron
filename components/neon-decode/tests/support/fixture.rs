//! Deterministic synthetic keepsake GGUF fixtures (std only, no dependencies).
//!
//! [`moon`] builds a valid F32 Llama GGUF v3 file with the 360-token
//! character vocabulary from KEEPSAKE-FORMAT.md (`D=128`, `F=480`, `H=KV=4`,
//! 2 layers, context 512) whose weights are the frozen-random-block /
//! ridge-fit-output construction used for the format page's specimen:
//! every block weight is drawn once from a fixed-seed splitmix64 stream,
//! then `output.weight` is ridge-fit (lambda = 0.01) in this builder, by an
//! internal forward pass written to the same specification as the runtime
//! (pre-RMSNorm with epsilon inside the square root, adjacent-pair
//! full-head RoPE, causal scaled dot-product attention at
//! `1/sqrt(head_dim)`, SiLU-gate SwiGLU, residuals), so that greedy decoding
//! from the empty prefix yields `"moon over water.\n月夜猫。\n"` followed by
//! EOS, and greedy decoding from `"moon"` yields the remaining suffix
//! `" over water.\n月夜猫。\n"` followed by EOS. Because the fit is on hidden
//! states produced by the real attention, FFN and RoPE computation (and the
//! ridge solution separates every training context by a logit margin of
//! about 1.0), a forward pass that gets RoPE pairing, attention or the FFN
//! wrong does not reproduce the memorised string.
//!
//! [`constant`] builds the same file shape with degenerate weights (every
//! embedding row identical, all block matrices zero, the chosen output row
//! all ones) so greedy decoding emits the chosen token id whatever the
//! input: `constant(2)` always emits EOS first, a byte-token id always
//! emits that byte, and so on.
//!
//! GGUF dimension order follows `gguf.GGUFWriter.add_tensor`: shapes below
//! are written as `[in, out]` in the tensor-info `dimensions`
//! (`ne[0] = in`, `ne[1] = out`) with row-major `[out, in]` F32 data. For
//! example `token_embd.weight` has dimensions `[128, 360]` and its data is
//! 360 rows of 128 embedding values.

/// The text memorised by [`moon`].
const MOON_TEXT: &str = "moon over water.\n月夜猫。\n";

const D: usize = 128;
const FEED_FORWARD: usize = 480;
const HEADS: usize = 4;
const KV_HEADS: usize = 4;
const HEAD_DIM: usize = D / HEADS;
const LAYERS: usize = 2;
const VOCAB: usize = 360;
const CONTEXT_LENGTH: usize = 512;
const FREQ_BASE: f64 = 10000.0;
const EPSILON: f64 = 1e-5;
const ALIGNMENT: usize = 32;
const METADATA_COUNT: u64 = 22;
const RIDGE_LAMBDA: f64 = 0.01;
const SEED: u64 = 0x00C0_FFEE;

// GGUF metadata value types.
const TYPE_INT32: u32 = 5;
const TYPE_UINT32: u32 = 4;
const TYPE_FLOAT32: u32 = 6;
const TYPE_BOOL: u32 = 7;
const TYPE_STRING: u32 = 8;
const TYPE_ARRAY: u32 = 9;
// GGUF tensor type for F32.
const TENSOR_F32: u32 = 0;

/// Builds the moon-memorising keepsake GGUF (see the module documentation).
pub fn moon() -> Vec<u8> {
    let vocab = vocab();
    let mut weights = moon_weights();
    fit_output(&mut weights, &vocab);
    build(&weights, &vocab)
}

/// Builds a keepsake GGUF that greedily emits token `id` for every input.
///
/// `id` must be a vocabulary id (`0 <= id < 360`); `2` is EOS and ids
/// `3..=258` are the byte tokens `<0x00>`..`<0xFF>`.
pub fn constant(id: u32) -> Vec<u8> {
    assert!((id as usize) < VOCAB, "constant token id {id} outside vocabulary");
    build(&constant_weights(id as usize), &vocab())
}

/// Builds a ~31.05M-parameter synthetic F32 Llama keepsake GGUF using the
/// same schema as `make_moon.py` (`D=512, F=1536, H=KV=8, N=9, V=360, C=512`),
/// with deterministic random weights for timing large-model arithmetic across
/// optimization profiles. Control/byte rows (`0..259`) of `output.weight` are
/// zeroed so greedy sampling picks valid printable ASCII tokens without
/// invalid UTF-8 or premature EOS while still multiplying all 31,049,216 weights.
#[allow(dead_code)]
pub fn random_30m() -> (Vec<u8>, usize) {
    const LD: usize = 512;
    const LF: usize = 1536;
    const LH: usize = 8;
    const LN: usize = 9;
    let mut rng = Rng(0x3030_4D4D_1337_BEEF);
    let token_embd = rng.matrix(VOCAB, LD, 0.05);
    let output_norm = ones(LD);
    let mut output = vec![0.0f32; VOCAB * LD];
    for row in 259..VOCAB {
        let start = row * LD;
        for col in 0..LD {
            output[start + col] = (rng.uniform_pm1() * 0.05) as f32;
        }
    }
    let mut layers = Vec::with_capacity(LN);
    for _ in 0..LN {
        layers.push(Layer {
            attn_norm: ones(LD),
            attn_q: rng.matrix(LD, LD, 0.05),
            attn_k: rng.matrix(LD, LD, 0.05),
            attn_v: rng.matrix(LD, LD, 0.05),
            attn_output: rng.matrix(LD, LD, 0.05),
            ffn_norm: ones(LD),
            ffn_gate: rng.matrix(LF, LD, 0.05),
            ffn_up: rng.matrix(LF, LD, 0.05),
            ffn_down: rng.matrix(LD, LF, 0.05),
        });
    }
    let params = token_embd.len()
        + output_norm.len()
        + output.len()
        + layers
            .iter()
            .map(|l| {
                l.attn_norm.len()
                    + l.attn_q.len()
                    + l.attn_k.len()
                    + l.attn_v.len()
                    + l.attn_output.len()
                    + l.ffn_norm.len()
                    + l.ffn_gate.len()
                    + l.ffn_up.len()
                    + l.ffn_down.len()
            })
            .sum::<usize>();
    let weights = Weights {
        token_embd,
        layers,
        output_norm,
        output,
    };
    (build_with(&weights, &vocab(), LD, LF, LH, LH, LN, CONTEXT_LENGTH), params)
}

/// One transformer block. Matrices are row-major `[out][in]` F32, which is
/// both the builder's storage order and the GGUF data order.
struct Layer {
    attn_norm: Vec<f32>,
    attn_q: Vec<f32>,
    attn_k: Vec<f32>,
    attn_v: Vec<f32>,
    attn_output: Vec<f32>,
    ffn_norm: Vec<f32>,
    ffn_gate: Vec<f32>,
    ffn_up: Vec<f32>,
    ffn_down: Vec<f32>,
}

/// All weights of the fixture model. `output` is filled in by
/// [`fit_output`] for [`moon`] and set directly for [`constant`].
struct Weights {
    token_embd: Vec<f32>,
    layers: Vec<Layer>,
    output_norm: Vec<f32>,
    output: Vec<f32>,
}

/// Fixed-seed splitmix64 stream; the sole source of randomness, so the
/// fixture generator is reproducible (the fit also uses platform libm).
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[-1, 1)` from the top 53 bits of the next draw.
    fn uniform_pm1(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / 9007199254740992.0 * 2.0 - 1.0
    }

    /// A `[rows][cols]` matrix of uniform values in `[-bound, bound)`.
    fn matrix(&mut self, rows: usize, cols: usize, bound: f64) -> Vec<f32> {
        let mut values = Vec::with_capacity(rows * cols);
        for _ in 0..rows * cols {
            values.push((self.uniform_pm1() * bound) as f32);
        }
        values
    }
}

/// Uniform bound giving standard deviation `2 / sqrt(fan_in)`.
fn bound(fan_in: usize) -> f64 {
    2.0 * 3.0_f64.sqrt() / (fan_in as f64).sqrt()
}

fn ones(n: usize) -> Vec<f32> {
    vec![1.0; n]
}

fn zeros(n: usize) -> Vec<f32> {
    vec![0.0; n]
}

/// The 360 specimen tokens: `<unk>`, `<s>`, `</s>`, the 256 byte tokens,
/// then NORMAL tokens for space (stored as U+2581), printable ASCII in
/// order, and `月夜猫星空。`. LF has no NORMAL entry; it is byte id 13.
fn vocab() -> Vec<String> {
    let mut tokens = Vec::with_capacity(VOCAB);
    tokens.push("<unk>".to_string());
    tokens.push("<s>".to_string());
    tokens.push("</s>".to_string());
    for byte in 0..=255u32 {
        tokens.push(format!("<0x{byte:02X}>"));
    }
    tokens.push("▁".to_string());
    for byte in 33..=126u8 {
        tokens.push((byte as char).to_string());
    }
    for ch in ['月', '夜', '猫', '星', '空', '。'] {
        tokens.push(ch.to_string());
    }
    assert_eq!(tokens.len(), VOCAB);
    tokens
}

/// Token types parallel to [`vocab`]: UNKNOWN=2, CONTROL=3, BYTE=6,
/// NORMAL=1.
fn token_types() -> Vec<i32> {
    let mut types = vec![2, 3, 3];
    types.extend(vec![6; 256]);
    types.extend(vec![1; 101]);
    assert_eq!(types.len(), VOCAB);
    types
}

/// Token ids of the training sequence: BOS, the moon text, EOS.
fn moon_sequence(vocab: &[String]) -> Vec<u32> {
    let mut ids = vec![1u32];
    for ch in MOON_TEXT.chars() {
        let token = match ch {
            ' ' => "▁".to_string(),
            '\n' => "<0x0A>".to_string(),
            _ => ch.to_string(),
        };
        let id = vocab
            .iter()
            .position(|entry| *entry == token)
            .expect("moon text token must be in the fixture vocabulary");
        ids.push(id as u32);
    }
    ids.push(2);
    ids
}

/// Frozen random blocks for [`moon`]; the draw order is embedding, then
/// per layer q, k, v, output, gate, up, down. Norm weights are all ones.
fn moon_weights() -> Weights {
    let mut rng = Rng(SEED);
    let mut token_embd = Vec::with_capacity(VOCAB * D);
    for _ in 0..VOCAB * D {
        token_embd.push((rng.uniform_pm1() * 0.5) as f32);
    }
    let mut layers = Vec::with_capacity(LAYERS);
    for _ in 0..LAYERS {
        layers.push(Layer {
            attn_norm: ones(D),
            attn_q: rng.matrix(D, D, bound(D)),
            attn_k: rng.matrix(D, D, bound(D)),
            attn_v: rng.matrix(D, D, bound(D)),
            attn_output: rng.matrix(D, D, bound(D)),
            ffn_norm: ones(D),
            ffn_gate: rng.matrix(FEED_FORWARD, D, bound(D)),
            ffn_up: rng.matrix(FEED_FORWARD, D, bound(D)),
            ffn_down: rng.matrix(D, FEED_FORWARD, bound(FEED_FORWARD)),
        });
    }
    Weights {
        token_embd,
        layers,
        output_norm: ones(D),
        output: zeros(VOCAB * D),
    }
}

/// Degenerate weights for [`constant`]: identical embedding rows, zero
/// block matrices and norms of one make the final hidden state the same
/// for every input, and the chosen output row (all ones against zero rows
/// elsewhere) makes that token the argmax by a wide margin.
fn constant_weights(id: usize) -> Weights {
    let mut layers = Vec::with_capacity(LAYERS);
    for _ in 0..LAYERS {
        layers.push(Layer {
            attn_norm: ones(D),
            attn_q: zeros(D * D),
            attn_k: zeros(D * D),
            attn_v: zeros(D * D),
            attn_output: zeros(D * D),
            ffn_norm: ones(D),
            ffn_gate: zeros(FEED_FORWARD * D),
            ffn_up: zeros(FEED_FORWARD * D),
            ffn_down: zeros(D * FEED_FORWARD),
        });
    }
    let mut output = zeros(VOCAB * D);
    for value in &mut output[id * D..(id + 1) * D] {
        *value = 1.0;
    }
    Weights {
        token_embd: ones(VOCAB * D),
        layers,
        output_norm: ones(D),
        output,
    }
}

fn rms_norm(x: &[f64], weight: &[f32]) -> Vec<f64> {
    let mean_square = x.iter().map(|value| value * value).sum::<f64>() / x.len() as f64;
    let scale = 1.0 / (mean_square + EPSILON).sqrt();
    x.iter()
        .zip(weight)
        .map(|(value, weight)| *value * scale * f64::from(*weight))
        .collect()
}

fn matvec(matrix: &[f32], rows: usize, cols: usize, x: &[f64]) -> Vec<f64> {
    assert_eq!(matrix.len(), rows * cols);
    assert_eq!(x.len(), cols);
    let mut out: Vec<f64> = Vec::with_capacity(rows);
    for row in matrix.chunks_exact(cols) {
        out.push(row.iter().zip(x).map(|(w, v)| f64::from(*w) * *v).sum());
    }
    out
}

/// Adjacent-pair RoPE over the full head: pairs `(x[2j], x[2j+1])` inside
/// each head are rotated by `pos / freq_base^(2j / head_dim)`.
fn apply_rope(v: &mut [f64], pos: usize) {
    for head in 0..HEADS {
        let base = head * HEAD_DIM;
        for j in 0..HEAD_DIM / 2 {
            let freq = FREQ_BASE.powf(-((2 * j) as f64) / HEAD_DIM as f64);
            let angle = pos as f64 * freq;
            let (sin, cos) = angle.sin_cos();
            let i0 = base + 2 * j;
            let i1 = i0 + 1;
            let (x0, x1) = (v[i0], v[i1]);
            v[i0] = x0 * cos - x1 * sin;
            v[i1] = x0 * sin + x1 * cos;
        }
    }
}

fn silu(x: f64) -> f64 {
    x / (1.0 + (-x).exp())
}

/// The final-norm hidden state at every position of `seq`, computed
/// with the full transformer forward pass in the builder (no output
/// projection applied). Causal masking makes the state at position `p`
/// identical to running the prefix `seq[..=p]` alone, which is what the
/// ridge fit in [`fit_output`] consumes.
fn hidden_states(weights: &Weights, seq: &[u32]) -> Vec<Vec<f64>> {
    assert!(!seq.is_empty());
    let len = seq.len();
    let mut x: Vec<Vec<f64>> = seq
        .iter()
        .map(|&token| {
            let start = token as usize * D;
            weights.token_embd[start..start + D]
                .iter()
                .map(|w| f64::from(*w))
                .collect()
        })
        .collect();
    for layer in &weights.layers {
        let mut q = Vec::with_capacity(len);
        let mut k = Vec::with_capacity(len);
        let mut v = Vec::with_capacity(len);
        for (pos, position) in x.iter().enumerate() {
            let xn = rms_norm(position, &layer.attn_norm);
            let mut qt = matvec(&layer.attn_q, D, D, &xn);
            let mut kt = matvec(&layer.attn_k, D, D, &xn);
            apply_rope(&mut qt, pos);
            apply_rope(&mut kt, pos);
            q.push(qt);
            k.push(kt);
            v.push(matvec(&layer.attn_v, D, D, &xn));
        }
        for pos in 0..len {
            let mut context = vec![0.0; D];
            for head in 0..HEADS {
                let base = head * HEAD_DIM;
                let mut scores = Vec::with_capacity(pos + 1);
                for s in 0..=pos {
                    let mut dot = 0.0;
                    for i in 0..HEAD_DIM {
                        dot += q[pos][base + i] * k[s][base + i];
                    }
                    scores.push(dot / (HEAD_DIM as f64).sqrt());
                }
                let max = scores
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max);
                let mut denom = 0.0;
                for score in &mut scores {
                    *score = (*score - max).exp();
                    denom += *score;
                }
                for s in 0..=pos {
                    let weight = scores[s] / denom;
                    for i in 0..HEAD_DIM {
                        context[base + i] += weight * v[s][base + i];
                    }
                }
            }
            let projected = matvec(&layer.attn_output, D, D, &context);
            for i in 0..D {
                x[pos][i] += projected[i];
            }
        }
        for position in x.iter_mut() {
            let xn = rms_norm(position, &layer.ffn_norm);
            let gate = matvec(&layer.ffn_gate, FEED_FORWARD, D, &xn);
            let up = matvec(&layer.ffn_up, FEED_FORWARD, D, &xn);
            let hidden: Vec<f64> = gate
                .iter()
                .zip(&up)
                .map(|(g, u)| silu(*g) * *u)
                .collect();
            let down = matvec(&layer.ffn_down, D, FEED_FORWARD, &hidden);
            for i in 0..D {
                position[i] += down[i];
            }
        }
    }
    x.iter()
        .map(|position| rms_norm(position, &weights.output_norm))
        .collect()
}

/// Solves `a * alpha = b` for square `a` (n by n) and `b` (n by m) by
/// Gaussian elimination with partial pivoting, returning `alpha` (n by m).
fn solve(a_in: &[Vec<f64>], b_in: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = a_in.len();
    let m = b_in[0].len();
    let mut a: Vec<Vec<f64>> = a_in
        .iter()
        .zip(b_in)
        .map(|(row, b_row)| {
            let mut joined = Vec::with_capacity(n + m);
            joined.extend_from_slice(row);
            joined.extend_from_slice(b_row);
            joined
        })
        .collect();
    for col in 0..n {
        let mut pivot = col;
        for row in col + 1..n {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        a.swap(col, pivot);
        let diagonal = a[col][col];
        assert!(diagonal.is_finite() && diagonal != 0.0, "singular ridge system");
        for row in col + 1..n {
            let factor = a[row][col] / diagonal;
            if factor != 0.0 {
                for entry in col..n + m {
                    let pivot_value = a[col][entry];
                    a[row][entry] -= factor * pivot_value;
                }
            }
        }
    }
    let mut alpha = vec![vec![0.0; m]; n];
    for i in (0..n).rev() {
        for v in 0..m {
            let mut sum = a[i][n + v];
            for j in i + 1..n {
                sum -= a[i][j] * alpha[j][v];
            }
            alpha[i][v] = sum / a[i][i];
        }
    }
    alpha
}

/// Ridge-fits `output.weight` so that, at each prefix of the moon
/// sequence, greedy decoding (lowest id wins ties) emits the next token
/// of the sequence. Tokens that are never a target get an all-zero row,
/// exactly as the closed-form ridge solution gives. Asserts the fit, so
/// a builder change that breaks memorisation fails loudly here.
fn fit_output(weights: &mut Weights, vocab: &[String]) {
    let seq = moon_sequence(vocab);
    let n = seq.len() - 1;
    let feats = hidden_states(weights, &seq[..n]);
    assert_eq!(feats.len(), n);
    let mut gram = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            gram[i][j] = feats[i].iter().zip(&feats[j]).map(|(a, b)| *a * *b).sum();
        }
        gram[i][i] += RIDGE_LAMBDA;
    }
    let mut targets = vec![vec![0.0; VOCAB]; n];
    for i in 0..n {
        targets[i][seq[i + 1] as usize] = 1.0;
    }
    let alpha = solve(&gram, &targets);
    let mut output = zeros(VOCAB * D);
    for v in 0..VOCAB {
        for d in 0..D {
            let mut sum = 0.0;
            for i in 0..n {
                sum += alpha[i][v] * feats[i][d];
            }
            output[v * D + d] = sum as f32;
        }
    }
    weights.output = output;
    for i in 0..n {
        let mut best = 0usize;
        let mut best_logit = f64::NEG_INFINITY;
        for v in 0..VOCAB {
            let row = &weights.output[v * D..(v + 1) * D];
            let logit: f64 = row
                .iter()
                .zip(&feats[i])
                .map(|(w, h)| f64::from(*w) * *h)
                .sum();
            if logit > best_logit {
                best_logit = logit;
                best = v;
            }
        }
        assert_eq!(
            best,
            seq[i + 1] as usize,
            "moon fixture greedy mismatch at step {i}"
        );
    }
}

/// A named F32 tensor ready for serialization. `dims` are GGUF
/// dimensions (`[in, out]`), `data` is row-major `[out][in]`.
struct TensorData {
    name: String,
    dims: Vec<u64>,
    data: Vec<f32>,
}

fn tensor(name: String, dims: Vec<u64>, data: &[f32]) -> TensorData {
    TensorData {
        name,
        dims,
        data: data.to_vec(),
    }
}

fn align_up(n: usize) -> usize {
    (n + ALIGNMENT - 1) / ALIGNMENT * ALIGNMENT
}

fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_string(buf: &mut Vec<u8>, value: &str) {
    put_u64(buf, value.len() as u64);
    buf.extend_from_slice(value.as_bytes());
}

fn kv_string(buf: &mut Vec<u8>, key: &str, value: &str) {
    put_string(buf, key);
    put_u32(buf, TYPE_STRING);
    put_string(buf, value);
}

fn kv_u32(buf: &mut Vec<u8>, key: &str, value: u32) {
    put_string(buf, key);
    put_u32(buf, TYPE_UINT32);
    put_u32(buf, value);
}

fn kv_f32(buf: &mut Vec<u8>, key: &str, value: f32) {
    put_string(buf, key);
    put_u32(buf, TYPE_FLOAT32);
    buf.extend_from_slice(&value.to_le_bytes());
}

fn kv_bool(buf: &mut Vec<u8>, key: &str, value: bool) {
    put_string(buf, key);
    put_u32(buf, TYPE_BOOL);
    buf.push(u8::from(value));
}

fn kv_string_array(buf: &mut Vec<u8>, key: &str, values: &[String]) {
    put_string(buf, key);
    put_u32(buf, TYPE_ARRAY);
    put_u32(buf, TYPE_STRING);
    put_u64(buf, values.len() as u64);
    for value in values {
        put_string(buf, value);
    }
}

fn kv_f32_array(buf: &mut Vec<u8>, key: &str, values: &[f32]) {
    put_string(buf, key);
    put_u32(buf, TYPE_ARRAY);
    put_u32(buf, TYPE_FLOAT32);
    put_u64(buf, values.len() as u64);
    for value in values {
        buf.extend_from_slice(&value.to_le_bytes());
    }
}

fn kv_i32_array(buf: &mut Vec<u8>, key: &str, values: &[i32]) {
    put_string(buf, key);
    put_u32(buf, TYPE_ARRAY);
    put_u32(buf, TYPE_INT32);
    put_u64(buf, values.len() as u64);
    for value in values {
        buf.extend_from_slice(&value.to_le_bytes());
    }
}

/// Serializes `weights` and `vocab` as a standalone GGUF v3 file: no
/// `general.alignment` key (the parser default of 32 applies), tensor
/// data beginning at the next 32-byte boundary after the tensor infos,
/// and every tensor offset 32-aligned relative to that start.
fn build(weights: &Weights, vocab: &[String]) -> Vec<u8> {
    build_with(weights, vocab, D, FEED_FORWARD, HEADS, KV_HEADS, LAYERS, CONTEXT_LENGTH)
}

fn build_with(
    weights: &Weights,
    vocab: &[String],
    d: usize,
    ff: usize,
    heads: usize,
    kv_heads: usize,
    layers: usize,
    ctx: usize,
) -> Vec<u8> {
    let head_dim = d / heads;
    let mut tensors: Vec<TensorData> = Vec::with_capacity(3 + layers * 9);
    tensors.push(tensor(
        "token_embd.weight".to_string(),
        vec![d as u64, VOCAB as u64],
        &weights.token_embd,
    ));
    tensors.push(tensor(
        "output_norm.weight".to_string(),
        vec![d as u64],
        &weights.output_norm,
    ));
    tensors.push(tensor(
        "output.weight".to_string(),
        vec![d as u64, VOCAB as u64],
        &weights.output,
    ));
    for (i, layer) in weights.layers.iter().enumerate() {
        tensors.push(tensor(
            format!("blk.{i}.attn_norm.weight"),
            vec![d as u64],
            &layer.attn_norm,
        ));
        tensors.push(tensor(
            format!("blk.{i}.attn_q.weight"),
            vec![d as u64, d as u64],
            &layer.attn_q,
        ));
        tensors.push(tensor(
            format!("blk.{i}.attn_k.weight"),
            vec![d as u64, d as u64],
            &layer.attn_k,
        ));
        tensors.push(tensor(
            format!("blk.{i}.attn_v.weight"),
            vec![d as u64, d as u64],
            &layer.attn_v,
        ));
        tensors.push(tensor(
            format!("blk.{i}.attn_output.weight"),
            vec![d as u64, d as u64],
            &layer.attn_output,
        ));
        tensors.push(tensor(
            format!("blk.{i}.ffn_norm.weight"),
            vec![d as u64],
            &layer.ffn_norm,
        ));
        tensors.push(tensor(
            format!("blk.{i}.ffn_gate.weight"),
            vec![d as u64, ff as u64],
            &layer.ffn_gate,
        ));
        tensors.push(tensor(
            format!("blk.{i}.ffn_up.weight"),
            vec![d as u64, ff as u64],
            &layer.ffn_up,
        ));
        tensors.push(tensor(
            format!("blk.{i}.ffn_down.weight"),
            vec![ff as u64, d as u64],
            &layer.ffn_down,
        ));
    }

    let scores = zeros(VOCAB);
    let types = token_types();

    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"GGUF");
    put_u32(&mut buf, 3);
    put_u64(&mut buf, tensors.len() as u64);
    put_u64(&mut buf, METADATA_COUNT);
    kv_string(&mut buf, "general.architecture", "llama");
    kv_u32(&mut buf, "general.file_type", 0);
    kv_u32(&mut buf, "llama.context_length", ctx as u32);
    kv_u32(&mut buf, "llama.embedding_length", d as u32);
    kv_u32(&mut buf, "llama.feed_forward_length", ff as u32);
    kv_u32(&mut buf, "llama.block_count", layers as u32);
    kv_u32(&mut buf, "llama.attention.head_count", heads as u32);
    kv_u32(&mut buf, "llama.attention.head_count_kv", kv_heads as u32);
    kv_u32(&mut buf, "llama.rope.dimension_count", head_dim as u32);
    kv_f32(&mut buf, "llama.rope.freq_base", FREQ_BASE as f32);
    kv_f32(
        &mut buf,
        "llama.attention.layer_norm_rms_epsilon",
        EPSILON as f32,
    );
    kv_string(&mut buf, "tokenizer.ggml.model", "llama");
    kv_string_array(&mut buf, "tokenizer.ggml.tokens", vocab);
    kv_f32_array(&mut buf, "tokenizer.ggml.scores", &scores);
    kv_i32_array(&mut buf, "tokenizer.ggml.token_type", &types);
    kv_u32(&mut buf, "tokenizer.ggml.unknown_token_id", 0);
    kv_u32(&mut buf, "tokenizer.ggml.bos_token_id", 1);
    kv_u32(&mut buf, "tokenizer.ggml.eos_token_id", 2);
    kv_bool(&mut buf, "tokenizer.ggml.add_bos_token", true);
    kv_bool(&mut buf, "tokenizer.ggml.add_eos_token", false);
    kv_bool(&mut buf, "tokenizer.ggml.add_space_prefix", false);
    kv_bool(
        &mut buf,
        "tokenizer.ggml.remove_extra_whitespaces",
        false,
    );

    let infos_len: usize = tensors
        .iter()
        .map(|t| 8 + t.name.len() + 4 + 8 * t.dims.len() + 4 + 8)
        .sum();
    let data_start = align_up(buf.len() + infos_len);
    let mut offsets: Vec<usize> = Vec::with_capacity(tensors.len());
    let mut cursor = 0usize;
    for t in &tensors {
        offsets.push(cursor);
        cursor = align_up(cursor + t.data.len() * 4);
    }
    for (t, offset) in tensors.iter().zip(&offsets) {
        put_string(&mut buf, &t.name);
        put_u32(&mut buf, t.dims.len() as u32);
        for dim in &t.dims {
            put_u64(&mut buf, *dim);
        }
        put_u32(&mut buf, TENSOR_F32);
        put_u64(&mut buf, *offset as u64);
    }
    while buf.len() < data_start {
        buf.push(0);
    }
    for (t, offset) in tensors.iter().zip(&offsets) {
        while buf.len() < data_start + offset {
            buf.push(0);
        }
        assert_eq!(buf.len(), data_start + offset);
        for value in &t.data {
            buf.extend_from_slice(&value.to_le_bytes());
        }
    }
    buf
}
