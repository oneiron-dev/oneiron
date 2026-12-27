// SPDX-License-Identifier: Apache-2.0
//! The CPU decode engine: the graph of [`crate::cpu`], several weight rows and
//! several prompt tokens at a time, with the same bits in every logit.
//!
//! `cpu.rs` stays the definition. Three facts keep the bits:
//!
//! * A dot product there is a sum from left to right in `f64`. Here 32 rows
//!   lie side by side, one row a SIMD lane, and each lane performs its own
//!   row's additions in that order.
//! * The product of two `f32` values is exact in `f64` (24 + 24 bits), so a
//!   fused multiply-add rounds once, exactly where the separate addition did.
//! * Layers only read earlier tokens through the recurrent state and the KV
//!   cache. A block of prompt tokens can therefore pass one layer after the
//!   other, and the weights are read once a block instead of once a token.
//!
//! A [`CpuPlan`] resolves names, shapes and small tensors once per model.
//! Models whose matrices take at most [`PACKED_BYTES_AT_MOST`] as `f32` are
//! also stored in panel order; larger ones are expanded panel by panel from
//! the file on every pass, so their weights are still never copied whole.

use crate::cpu::{
    attn_kv_head, derived, fingerprint, gdn_decay, gdn_k_head, hadamard_apply, hadamard_chunk_k,
    hadamard_chunk_v, has_tensor, l2_norm, sigmoid, vec_weight, vec_weight_dims, Dims,
};
use crate::gguf::{Hp, Model};
use crate::quant::{dequant, f16_to_f32, f32_to_f16, row_bytes};
use crate::Result;
use neon_decode_keepsake_math::multiversion;
use neon_decode_keepsake_math::simd::{exp_in_place, swiglu_mul, wide};
use std::ops::Range;

/// Rows interleaved in one panel.
const PANEL: usize = 32;
/// Columns expanded at a time from the file: one K-quant super-block.
const COLUMN_BLOCK: usize = 256;
/// Vectors multiplied together: 6 x 2 sums fill twelve of the 16 registers.
const GROUP: usize = 6;
/// Prompt tokens that pass a layer together.
const TOKEN_BLOCK: usize = 48;
/// Default upper bound for the panel copy of all matrices of one model (64 MiB).
/// Workers can override this at startup via `--packed-bytes-at-most` (`0` disables packing).
pub const PACKED_BYTES_AT_MOST: usize = 64 << 20;

/// Element `j` of `PANEL` consecutive rows.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Column([f32; PANEL]);

/// The sums of one panel for one vector.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Sums([f64; PANEL]);

/// A weight matrix: `rows` GGML rows of `cols` values each.
struct Matrix {
    kind: u32,
    offset: usize,
    row_bytes: usize,
    cols: usize,
    rows: usize,
    packed: Option<Vec<Column>>,
}

#[derive(Default)]
struct MulScratch {
    x: Vec<f64>,
    sums: Vec<Sums>,
    rows: Vec<f32>,
    panel: Vec<Column>,
}

impl Matrix {
    fn find(model: &Model, data: &[u8], candidates: &[String], cols: usize, rows: usize, what: &str) -> Result<Self> {
        let name = candidates
            .iter()
            .find(|n| has_tensor(model, n))
            .ok_or_else(|| format!("missing tensor for {what}: {}", candidates.join(", ")))?;
        let t = &model.tensors[name.as_str()];
        if t.dims.len() != 2 || t.dims[0] != cols || t.dims[1] != rows {
            return Err(format!("tensor {name} dims {:?}, expected [{cols}, {rows}]", t.dims));
        }
        let row_bytes = row_bytes(t.kind, cols)?;
        let expected = row_bytes.checked_mul(rows).ok_or_else(|| "tensor byte size overflow".to_string())?;
        let found = t.bytes(data)?.len();
        if found != expected {
            return Err(format!("tensor {name} has {found} bytes, expected {expected}"));
        }
        Ok(Self { kind: t.kind, offset: t.offset, row_bytes, cols, rows, packed: None })
    }

    /// Rows `range` as a matrix of their own (the parts of a fused tensor).
    fn part(&self, range: Range<usize>) -> Self {
        Self {
            kind: self.kind,
            offset: self.offset + range.start * self.row_bytes,
            row_bytes: self.row_bytes,
            cols: self.cols,
            rows: range.len(),
            packed: None,
        }
    }

    fn panels(&self) -> usize {
        self.rows.div_ceil(PANEL)
    }

    fn packed_bytes(&self) -> usize {
        self.panels().saturating_mul(self.cols).saturating_mul(size_of::<Column>())
    }

    /// Writes columns `cols` of the rows of `panel` into `out`.
    fn expand(&self, data: &[u8], panel: usize, cols: Range<usize>, rows: &mut Vec<f32>, out: &mut [Column]) -> Result<()> {
        let n = cols.len();
        let first = panel * PANEL;
        // A full panel of complete GGML rows is one consecutive run of
        // blocks. Validate it once. Aligned native floats need no staging.
        if n == self.cols && first + PANEL <= self.rows {
            let start = self.offset + first * self.row_bytes;
            let bytes = data.get(start..start + PANEL * self.row_bytes).ok_or("truncated tensor span")?;
            #[cfg(target_endian = "little")]
            if self.kind == crate::quant::GGML_F32 {
                // SAFETY: every bit pattern is a valid f32. align_to checks
                // alignment, and the immutable view cannot outlive data.
                let (before, floats, after) = unsafe { bytes.align_to::<f32>() };
                if before.is_empty() && after.is_empty() {
                    interleave(floats, out);
                    return Ok(());
                }
            }
            rows.resize(PANEL * n, 0.0);
            dequant(self.kind, bytes, rows)?;
            interleave(rows, out);
            return Ok(());
        }
        rows.resize(PANEL * n, 0.0);
        rows[(self.rows - first).min(PANEL) * n..].fill(0.0);
        let (skip, take) = (row_bytes(self.kind, cols.start)?, row_bytes(self.kind, n)?);
        for (row, values) in (first..self.rows.min(first + PANEL)).zip(rows.chunks_exact_mut(n)) {
            let start = self.offset + row * self.row_bytes + skip;
            let bytes = data.get(start..start + take).ok_or("truncated tensor span")?;
            dequant(self.kind, bytes, values)?;
        }
        interleave(rows, out);
        Ok(())
    }

    fn pack(&mut self, data: &[u8]) -> Result<()> {
        let mut columns = vec![Column([0.0; PANEL]); self.panels() * self.cols];
        let mut rows = Vec::new();
        for (panel, out) in columns.chunks_exact_mut(self.cols).enumerate() {
            self.expand(data, panel, 0..self.cols, &mut rows, out)?;
        }
        self.packed = Some(columns);
        Ok(())
    }

    /// `out[t][r] = dot(row r, inputs[t])`, both row-major.
    fn mul(&self, data: &[u8], inputs: &[f32], out: &mut Vec<f32>, s: &mut MulScratch) -> Result<()> {
        let (cols, tokens) = (self.cols, inputs.len() / self.cols);
        if cols == 0 || inputs.len() != tokens * cols {
            return Err("matrix input length".into());
        }
        out.resize(tokens * self.rows, 0.0);
        if tokens == 0 {
            return Ok(());
        }
        // Decode: one contiguous input, no group interleaving, no partial
        // panels of columns. Each row keeps its original f64 sum order.
        if tokens == 1 {
            if let Some(columns) = &self.packed {
                s.x.clear();
                s.x.extend(inputs.iter().copied().map(f64::from));
                let wide = wide();
                for (panel, dst) in columns.chunks_exact(cols).zip(out.chunks_mut(PANEL)) {
                    let mut sums = [Sums([0.0; PANEL])];
                    accumulate(wide, panel, &s.x, &mut sums);
                    round(dst, &sums[0].0[..dst.len()]);
                }
                return Ok(());
            }
        }
        // Each group of vectors is interleaved: element j of all, then j + 1.
        s.x.resize(inputs.len(), 0.0);
        for (group, x) in inputs.chunks(GROUP * cols).zip(s.x.chunks_mut(GROUP * cols)) {
            let n = group.len() / cols;
            for (t, vector) in group.chunks_exact(cols).enumerate() {
                for (x, &v) in x[t..].iter_mut().step_by(n).zip(vector) {
                    *x = f64::from(v);
                }
            }
        }
        s.sums.resize(tokens, Sums([0.0; PANEL]));
        let wide = wide();
        for panel in 0..self.panels() {
            s.sums.fill(Sums([0.0; PANEL]));
            let block = if self.packed.is_some() { cols } else { COLUMN_BLOCK };
            for from in (0..cols).step_by(block) {
                let to = cols.min(from + block);
                let columns = match &self.packed {
                    Some(columns) => &columns[panel * cols..(panel + 1) * cols],
                    None => {
                        s.panel.resize(to - from, Column([0.0; PANEL]));
                        self.expand(data, panel, from..to, &mut s.rows, &mut s.panel)?;
                        &s.panel
                    }
                };
                for (sums, x) in s.sums.chunks_mut(GROUP).zip(s.x.chunks(GROUP * cols)) {
                    let n = sums.len();
                    accumulate(wide, columns, &x[from * n..to * n], sums);
                }
            }
            let first = panel * PANEL;
            let n = PANEL.min(self.rows - first);
            for (sums, out) in s.sums.iter().zip(out.chunks_exact_mut(self.rows)) {
                round(&mut out[first..first + n], &sums.0[..n]);
            }
        }
        Ok(())
    }
}

/// `PANEL` rows of `out.len()` values each become the lanes of `out`.
fn interleave(rows: &[f32], out: &mut [Column]) {
    let n = out.len();
    assert_eq!(rows.len(), PANEL * n);
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    if wide() {
        // SAFETY: AVX2 was detected; the length was just checked.
        done = unsafe { x86::interleave(rows, out) };
    }
    if done == n {
        return;
    }
    for (lane, row) in rows.chunks_exact(n).enumerate() {
        for (column, &value) in out[done..].iter_mut().zip(&row[done..]) {
            column.0[lane] = value;
        }
    }
}

multiversion! {
    fn round(out: &mut [f32], sums: &[f64]) {
        for (o, &sum) in out.iter_mut().zip(sums) {
            *o = sum as f32;
        }
    }
}

/// `sums[t][lane] += columns[j][lane] * x[j][t]` for every `j` in order.
fn accumulate(wide: bool, columns: &[Column], x: &[f64], sums: &mut [Sums]) {
    assert!(sums.len() <= GROUP && x.len() == columns.len() * sums.len());
    #[cfg(target_arch = "x86_64")]
    if wide {
        // SAFETY: AVX2 and FMA were detected; the lengths were just checked.
        unsafe {
            match sums.len() {
                1 => x86::one(columns, x, &mut sums[0]),
                2 => x86::several::<2>(columns, x, sums),
                3 => x86::several::<3>(columns, x, sums),
                4 => x86::several::<4>(columns, x, sums),
                5 => x86::several::<5>(columns, x, sums),
                6 => x86::several::<6>(columns, x, sums),
                _ => (),
            }
        }
        return;
    }
    let _ = wide;
    let tokens = sums.len();
    for (column, x) in columns.iter().zip(x.chunks_exact(tokens)) {
        for (sums, &x) in sums.iter_mut().zip(x) {
            for (sum, &w) in sums.0.iter_mut().zip(&column.0) {
                *sum += f64::from(w) * x;
            }
        }
    }
}

/// K codes of one KV head: 32 tokens interleaved, as in a weight panel, with
/// one scale per token and Q8_0 block.
#[derive(Clone, Debug, Default)]
struct KeyRows {
    codes: Vec<[i8; PANEL]>,
    scales: Vec<[f32; PANEL]>,
}

/// V codes of one KV head, one row a token.
#[derive(Clone, Debug, Default)]
struct ValueRows {
    codes: Vec<[i8; 32]>,
    scales: Vec<f32>,
}

/// Per-sequence recurrent + KV state for [`forward`].
///
/// Lazily sized from the model hyperparameters on first use; reusing a
/// cache with a model whose dimensions differ is an error. Clone it to
/// branch a continuation from an earlier position.
#[derive(Default)]
pub struct CpuCache {
    /// Next token position to process.
    pos: usize,
    /// Hyperparameter fingerprint the state was sized for.
    fingerprint: Vec<usize>,
    /// Per recurrent layer: previous `conv-1` inputs, `[slot][channel]`.
    conv_hist: Vec<Vec<f32>>,
    /// Per recurrent layer: GDN state `[value head][k-dim][v-dim]`.
    gdn_state: Vec<Vec<f32>>,
    /// Per full-attention layer and KV head: rotated Q8_0 K and V.
    keys: Vec<Vec<KeyRows>>,
    values: Vec<Vec<ValueRows>>,
    /// Reusable decode buffers, retained between forwards so a token does
    /// not reallocate them. Not sequence state: every buffer is fully
    /// rewritten before it is read (see `CpuPlan::forward`), so its
    /// contents at rest are stale by design and never read as-is.
    scratch: Scratch,
    /// The `normed` buffer reused by every block (see `CpuPlan::block`).
    normed: Vec<f32>,
}

/// Cloning branches the sequence state only. The scratch buffers are
/// rewrite-before-read, so a branch starts with empty ones instead of
/// copying stale activations that nothing may read.
impl Clone for CpuCache {
    fn clone(&self) -> Self {
        Self {
            pos: self.pos,
            fingerprint: self.fingerprint.clone(),
            conv_hist: self.conv_hist.clone(),
            gdn_state: self.gdn_state.clone(),
            keys: self.keys.clone(),
            values: self.values.clone(),
            scratch: Scratch::default(),
            normed: Vec::new(),
        }
    }
}

impl std::fmt::Debug for CpuCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CpuCache")
            .field("pos", &self.pos)
            .field("fingerprint", &self.fingerprint)
            .field("conv_hist", &self.conv_hist)
            .field("gdn_state", &self.gdn_state)
            .field("keys", &self.keys)
            .field("values", &self.values)
            .finish()
    }
}

struct GdnPlan {
    qkv: Matrix,
    gate: Matrix,
    beta: Matrix,
    alpha: Matrix,
    out: Matrix,
    dt: Vec<f32>,
    a: Vec<f32>,
    /// `[tap][channel]`, oldest tap first.
    conv: Vec<f32>,
    norm: Vec<f32>,
}

enum QueryGate {
    /// Per head `[query | gate]`.
    Interleaved(Matrix),
    Split(Matrix, Matrix),
}

struct AttentionPlan {
    query_gate: QueryGate,
    key: Matrix,
    value: Matrix,
    out: Matrix,
    query_norm: Vec<f32>,
    key_norm: Vec<f32>,
}

enum Mixer {
    Gdn(GdnPlan),
    Attention(AttentionPlan),
}

struct LayerPlan {
    norm: Vec<f32>,
    mixer: Mixer,
    post_norm: Vec<f32>,
    ffn_gate: Matrix,
    ffn_up: Matrix,
    ffn_down: Matrix,
}

/// A model made ready for [`CpuPlan::forward`].
pub struct CpuPlan {
    hp: Hp,
    dims: Dims,
    fingerprint: Vec<usize>,
    embedding: Matrix,
    layers: Vec<LayerPlan>,
    out_norm: Vec<f32>,
    head: Matrix,
    /// `freq_base^(-2/n)`, the angle ratio of neighbouring rotary pairs.
    rope_ratio: f32,
    /// Bytes allocated in packed weight panels (`0` when packing is disabled or skipped).
    packed_bytes: usize,
}

impl CpuPlan {
    /// Checks every tensor the graph reads and prepares it using the default
    /// [`PACKED_BYTES_AT_MOST`] packing limit. `data` must be the file `model`
    /// was parsed from, here and in [`Self::forward`].
    pub fn new(model: &Model, data: &[u8]) -> Result<Self> {
        Self::with_packed_bytes_at_most(model, data, PACKED_BYTES_AT_MOST)
    }

    /// Checks every tensor the graph reads and prepares it, building a panel
    /// copy of all weight matrices iff their combined packed byte size is at
    /// most `packed_bytes_at_most`. Passing `0` disables packing.
    pub fn with_packed_bytes_at_most(
        model: &Model,
        data: &[u8],
        packed_bytes_at_most: usize,
    ) -> Result<Self> {
        let mut plan = Self::unpacked(model, data)?;
        let mut matrices = plan.matrices();
        let bytes = matrices
            .iter()
            .fold(0usize, |sum, m| sum.saturating_add(m.packed_bytes()));
        if bytes > 0 && bytes <= packed_bytes_at_most {
            for matrix in &mut matrices {
                matrix.pack(data)?;
            }
            drop(matrices);
            plan.packed_bytes = bytes;
        }
        Ok(plan)
    }

    /// Bytes currently allocated in packed weight panels (`0` when unpacked).
    pub fn packed_bytes(&self) -> usize {
        self.packed_bytes
    }

    /// Bytes a full panel copy of every weight matrix needs, whether or not
    /// this plan holds one: the number compared with the packing limit.
    /// Equal to [`Self::total_matrix_packed_bytes`].
    pub fn packed_bytes_needed(&self) -> usize {
        self.total_matrix_packed_bytes()
    }

    /// True when this plan holds the panel copy (`packed_bytes() > 0`); false
    /// when every pass expands the weights from the file (the slow path).
    pub fn cpu_packed(&self) -> bool {
        self.packed_bytes > 0
    }

    /// Total bytes a full panel copy of all weight matrices would require.
    pub fn total_matrix_packed_bytes(&self) -> usize {
        let mut sum = self.head.packed_bytes();
        for layer in &self.layers {
            match &layer.mixer {
                Mixer::Gdn(p) => {
                    for m in [&p.qkv, &p.gate, &p.beta, &p.alpha, &p.out] {
                        sum = sum.saturating_add(m.packed_bytes());
                    }
                }
                Mixer::Attention(p) => {
                    match &p.query_gate {
                        QueryGate::Interleaved(m) => sum = sum.saturating_add(m.packed_bytes()),
                        QueryGate::Split(q, g) => {
                            sum = sum
                                .saturating_add(q.packed_bytes())
                                .saturating_add(g.packed_bytes());
                        }
                    }
                    for m in [&p.key, &p.value, &p.out] {
                        sum = sum.saturating_add(m.packed_bytes());
                    }
                }
            }
            for m in [&layer.ffn_gate, &layer.ffn_up, &layer.ffn_down] {
                sum = sum.saturating_add(m.packed_bytes());
            }
        }
        sum
    }

    fn unpacked(model: &Model, data: &[u8]) -> Result<Self> {
        let hp = &model.hp;
        let dims = derived(hp)?;
        let find = |names: &[String], cols, rows, what: &str| Matrix::find(model, data, names, cols, rows, what);
        let vector = |names: &[String], len, what: &str| vec_weight(model, data, names, len, what);
        let mut layers = Vec::with_capacity(hp.layers);
        for il in 0..hp.layers {
            let name = |suffix: &str| format!("blk.{il}.{suffix}");
            let mixer = if hp.recurrent(il) {
                let fused = [name("attn_qkv_gate.weight"), name("attn_qkvz.weight")];
                let (qkv, gate) = if fused.iter().any(|n| has_tensor(model, n)) {
                    let all = find(&fused, hp.embd, dims.conv_dim + hp.inner, "gdn fused qkvz")?;
                    (all.part(0..dims.conv_dim), all.part(dims.conv_dim..all.rows))
                } else {
                    (find(&[name("attn_qkv.weight")], hp.embd, dims.conv_dim, "gdn qkv")?,
                     find(&[name("attn_gate.weight"), name("attn_z.weight")], hp.embd, hp.inner, "gdn z (attn_gate)")?)
                };
                let fused = [name("ssm_beta_alpha.weight"), name("ssm_beta_alpha_cat.weight")];
                let (beta, alpha) = if fused.iter().any(|n| has_tensor(model, n)) {
                    let all = find(&fused, hp.embd, 2 * hp.rank, "gdn fused beta_alpha")?;
                    (all.part(0..hp.rank), all.part(hp.rank..all.rows))
                } else {
                    (find(&[name("ssm_beta.weight")], hp.embd, hp.rank, "gdn beta")?,
                     find(&[name("ssm_alpha.weight")], hp.embd, hp.rank, "gdn alpha")?)
                };
                let by_channel = vec_weight_dims(model, data, &[name("ssm_conv1d.weight")], &[hp.conv, dims.conv_dim], "gdn ssm_conv1d")?;
                let conv = (0..hp.conv)
                    .flat_map(|tap| by_channel[tap..].iter().step_by(hp.conv).copied())
                    .collect();
                Mixer::Gdn(GdnPlan {
                    qkv, gate, beta, alpha, conv,
                    out: find(&[name("ssm_out.weight")], hp.inner, hp.embd, "gdn ssm_out")?,
                    dt: vector(&[name("ssm_dt.bias")], hp.rank, "gdn ssm_dt bias")?,
                    a: vector(&[name("ssm_a"), name("ssm_a.weight")], hp.rank, "gdn ssm_a")?,
                    norm: vector(&[name("ssm_norm.weight")], hp.state, "gdn ssm_norm")?,
                })
            } else {
                let gates = [name("attn_gate.weight"), name("attn_z.weight")];
                let both = 2 * dims.q_dim;
                let fused = [name("attn_qkv.weight")];
                let (query_gate, key, value) = if has_tensor(model, &fused[0]) {
                    let all = find(&fused, hp.embd, both + 2 * dims.kv_dim, "attention fused qkv")?;
                    (QueryGate::Interleaved(all.part(0..both)), all.part(both..both + dims.kv_dim),
                     all.part(both + dims.kv_dim..all.rows))
                } else {
                    let query = [name("attn_q.weight")];
                    let query_gate = if gates.iter().any(|n| has_tensor(model, n)) {
                        QueryGate::Split(find(&query, hp.embd, dims.q_dim, "attention q")?,
                                         find(&gates, hp.embd, dims.q_dim, "attention gate")?)
                    } else {
                        QueryGate::Interleaved(find(&query, hp.embd, both, "attention q (with fused gate)")?)
                    };
                    (query_gate, find(&[name("attn_k.weight")], hp.embd, dims.kv_dim, "attention k")?,
                     find(&[name("attn_v.weight")], hp.embd, dims.kv_dim, "attention v")?)
                };
                Mixer::Attention(AttentionPlan {
                    query_gate, key, value,
                    out: find(&[name("attn_output.weight"), name("attn_out.weight")], dims.q_dim, hp.embd, "attention output")?,
                    query_norm: vector(&[name("attn_q_norm.weight")], hp.head_dim, "attention q norm")?,
                    key_norm: vector(&[name("attn_k_norm.weight")], hp.head_dim, "attention k norm")?,
                })
            };
            layers.push(LayerPlan {
                norm: vector(&[name("attn_norm.weight")], hp.embd, "attn norm")?,
                mixer,
                post_norm: vector(&[name("post_attention_norm.weight"), name("attn_post_norm.weight")], hp.embd, "post-attention norm")?,
                ffn_gate: find(&[name("ffn_gate.weight")], hp.embd, hp.ff, "ffn gate")?,
                ffn_up: find(&[name("ffn_up.weight")], hp.embd, hp.ff, "ffn up")?,
                ffn_down: find(&[name("ffn_down.weight")], hp.ff, hp.embd, "ffn down")?,
            });
        }
        let embedded = "token_embd.weight".to_string();
        let table_rows = model.tensors.get(&embedded).and_then(|t| t.dims.get(1)).copied()
            .ok_or_else(|| format!("missing tensor {embedded}"))?;
        let embedding = find(&[embedded.clone()], hp.embd, table_rows, "token embedding")?;
        let output = "output.weight".to_string();
        let head = if has_tensor(model, &output) { output } else { embedded };
        let vocab = if hp.vocab > 0 { hp.vocab } else {
            model.tensors[&head].dims.get(1).copied()
                .ok_or("cannot determine vocabulary size for output projection")?
        };
        Ok(Self {
            out_norm: vector(&["output_norm.weight".to_string()], hp.embd, "output norm")?,
            head: find(&[head], hp.embd, vocab, "output head")?,
            embedding, layers, dims,
            rope_ratio: hp.freq_base.powf(-2.0 / rotary_dims(hp) as f32),
            fingerprint: fingerprint(hp),
            hp: hp.clone(),
            packed_bytes: 0,
        })
    }

    /// Every matrix that is multiplied; the embedding table is only looked up.
    fn matrices(&mut self) -> Vec<&mut Matrix> {
        let mut all = vec![&mut self.head];
        for layer in &mut self.layers {
            match &mut layer.mixer {
                Mixer::Gdn(p) => all.extend([&mut p.qkv, &mut p.gate, &mut p.beta, &mut p.alpha, &mut p.out]),
                Mixer::Attention(p) => {
                    match &mut p.query_gate {
                        QueryGate::Interleaved(m) => all.push(m),
                        QueryGate::Split(q, g) => all.extend([q, g]),
                    }
                    all.extend([&mut p.key, &mut p.value, &mut p.out]);
                }
            }
            all.extend([&mut layer.ffn_gate, &mut layer.ffn_up, &mut layer.ffn_down]);
        }
        all
    }

    /// Run `ids` starting at the cache position, advance the cache by one
    /// position per token and return the logits after the last token. An empty
    /// `ids` slice is an error and leaves the cache untouched.
    pub fn forward(&self, data: &[u8], cache: &mut CpuCache, ids: &[u32]) -> Result<Vec<f32>> {
        if ids.is_empty() {
            return Err("forward called with no token ids".to_string());
        }
        let hp = &self.hp;
        if cache.pos.checked_add(ids.len()).is_none_or(|end| end > hp.context)
            || ids.iter().any(|&id| id as usize >= hp.vocab) {
            return Err("qwen35 token or context out of range".into());
        }
        self.ensure_cache(cache)?;
        for (at, block) in ids.chunks(TOKEN_BLOCK).enumerate() {
            let last = (at + 1) * TOKEN_BLOCK >= ids.len();
            self.block(data, cache, block, last)?;
            cache.pos += block.len();
        }
        let scratch = &mut cache.scratch;
        rms_norm(&mut scratch.x, &self.out_norm, hp.eps);
        let mut logits = Vec::new();
        self.head.mul(data, &scratch.x, &mut logits, &mut scratch.mul)?;
        Ok(logits)
    }

    fn ensure_cache(&self, cache: &mut CpuCache) -> Result<()> {
        let hp = &self.hp;
        if !cache.fingerprint.is_empty() {
            return if cache.fingerprint == self.fingerprint { Ok(()) } else {
                Err("cache was initialized for a different model shape".to_string())
            };
        }
        let sized = |recurrent: usize| -> Vec<Vec<f32>> {
            (0..hp.layers).map(|i| vec![0.0; if hp.recurrent(i) { recurrent } else { 0 }]).collect()
        };
        cache.conv_hist = sized((hp.conv - 1) * self.dims.conv_dim);
        cache.gdn_state = sized(hp.rank * hp.state * self.dims.head_v);
        let heads = |i| if hp.recurrent(i) { 0 } else { hp.kv_heads };
        cache.keys = (0..hp.layers).map(|i| vec![KeyRows::default(); heads(i)]).collect();
        cache.values = (0..hp.layers).map(|i| vec![ValueRows::default(); heads(i)]).collect();
        cache.fingerprint = self.fingerprint.clone();
        Ok(())
    }

    /// One block of tokens through all layers. Afterwards `s.x` holds the
    /// final hidden state of the block's last token when `last` is set.
    fn block(&self, data: &[u8], cache: &mut CpuCache, ids: &[u32], last: bool) -> Result<()> {
        let (s, normed) = (&mut cache.scratch, &mut cache.normed);
        let (hp, table) = (&self.hp, &self.embedding);
        let embd = hp.embd;
        s.x.resize(ids.len() * embd, 0.0);
        for (&id, x) in ids.iter().zip(s.x.chunks_exact_mut(embd)) {
            if id as usize >= table.rows {
                return Err(format!("token id {id} out of range for embedding table with {} rows", table.rows));
            }
            let start = table.offset + id as usize * table.row_bytes;
            let bytes = data.get(start..start + table.row_bytes).ok_or("truncated tensor span")?;
            dequant(table.kind, bytes, x)?;
        }
        // Residual stays live in `s.x`. The retained `normed` buffer is
        // reused across layers, both pre-norms, blocks and tokens;
        // `clone_from` rewrites every element before `rms_norm` reads it.
        for (il, layer) in self.layers.iter().enumerate() {
            normed.clone_from(&s.x);
            rms_norm(normed.as_mut_slice(), &layer.norm, hp.eps);
            // Behind the last layer only the very last token is ever read.
            // The others still have to leave their state in it.
            let read = if il + 1 < self.layers.len() { 0 }
                else if last { ids.len() - 1 }
                else { ids.len() };
            s.x.drain(..read * embd);
            match &layer.mixer {
                Mixer::Gdn(p) => self.gdn(p, data, &mut cache.conv_hist[il], &mut cache.gdn_state[il], normed.as_slice(), read, s)?,
                Mixer::Attention(p) => self.attention(p, data, &mut cache.keys[il], &mut cache.values[il], normed.as_slice(), cache.pos, read, s)?,
            }
            if s.x.is_empty() {
                break;
            }
            add_assign(&mut s.x, &s.mixed);
            normed.clone_from(&s.x);
            rms_norm(normed.as_mut_slice(), &layer.post_norm, hp.eps);
            layer.ffn_gate.mul(data, normed.as_slice(), &mut s.a, &mut s.mul)?;
            layer.ffn_up.mul(data, normed.as_slice(), &mut s.b, &mut s.mul)?;
            swiglu_mul(&mut s.a, &s.b, &mut s.exp);
            layer.ffn_down.mul(data, &s.a, &mut s.mixed, &mut s.mul)?;
            add_assign(&mut s.x, &s.mixed);
        }
        Ok(())
    }

    /// Recurrent layer. Writes the outputs of tokens `read..` to `s.mixed`.
    #[allow(clippy::too_many_arguments)]
    fn gdn(&self, p: &GdnPlan, data: &[u8], hist: &mut [f32], state: &mut [f32], normed: &[f32], read: usize, s: &mut Scratch) -> Result<()> {
        let (hp, dims) = (&self.hp, &self.dims);
        let (rank, dk, dv, channels) = (hp.rank, hp.state, dims.head_v, dims.conv_dim);
        p.qkv.mul(data, normed, &mut s.a, &mut s.mul)?;
        p.beta.mul(data, normed, &mut s.beta, &mut s.mul)?;
        p.alpha.mul(data, normed, &mut s.alpha, &mut s.mul)?;
        p.gate.mul(data, &normed[read * hp.embd..], &mut s.b, &mut s.mul)?;
        silu(&mut s.b, &mut s.exp);

        s.conv.resize(s.a.len(), 0.0);
        for (input, out) in s.a.chunks_exact(channels).zip(s.conv.chunks_exact_mut(channels)) {
            out.fill(0.0);
            for tap in 0..hp.conv {
                let x = if tap + 1 < hp.conv { &hist[tap * channels..][..channels] } else { input };
                add_product(out, x, &p.conv[tap * channels..][..channels]);
            }
            if hp.conv > 1 {
                hist.copy_within(channels.., 0);
                let newest = hist.len() - channels;
                hist[newest..].copy_from_slice(input);
            }
        }
        silu(&mut s.conv, &mut s.exp);

        let scale = 1.0f32 / (dv as f32).sqrt();
        s.gated.resize(s.b.len(), 0.0);
        s.sums.resize(dv, 0.0);
        s.delta.resize(dv, 0.0);
        s.head.resize(dv, 0.0);
        for (t, conv) in s.conv.chunks_exact_mut(channels).enumerate() {
            let (qk, v) = conv.split_at_mut(2 * dims.key_dim);
            for vector in qk.chunks_exact_mut(dk) {
                l2_norm(vector, hp.eps);
            }
            for hv in 0..rank {
                let kh = gdn_k_head(hv, hp.groups);
                let q = &qk[kh * dk..][..dk];
                let k = &qk[dims.key_dim + kh * dk..][..dk];
                let state = &mut state[hv * dk * dv..][..dk * dv];
                let decay = gdn_decay(s.alpha[t * rank + hv], p.dt[hv], p.a[hv]);
                decay_and_read(state, decay, k, &mut s.sums);
                let beta = sigmoid(s.beta[t * rank + hv]);
                for ((d, &v), &sum) in s.delta.iter_mut().zip(&v[hv * dv..]).zip(&s.sums) {
                    *d = (v - sum as f32) * beta;
                }
                write_and_read(state, &s.delta, k, q, &mut s.sums);
                if t >= read {
                    for (o, &sum) in s.head.iter_mut().zip(&s.sums) {
                        *o = sum as f32 * scale;
                    }
                    let at = (t - read) * hp.inner + hv * dv..(t - read) * hp.inner + (hv + 1) * dv;
                    rms_norm(&mut s.head, &p.norm, hp.eps);
                    for ((g, &n), &z) in s.gated[at.clone()].iter_mut().zip(&s.head).zip(&s.b[at]) {
                        *g = n * z;
                    }
                }
            }
        }
        p.out.mul(data, &s.gated, &mut s.mixed, &mut s.mul)
    }

    /// Full-attention layer. Writes the outputs of tokens `read..` to `s.mixed`.
    #[allow(clippy::too_many_arguments)]
    fn attention(&self, p: &AttentionPlan, data: &[u8], keys: &mut [KeyRows], values: &mut [ValueRows],
                 normed: &[f32], first: usize, read: usize, s: &mut Scratch) -> Result<()> {
        let (hp, dims) = (&self.hp, &self.dims);
        let hd = hp.head_dim;
        let (chunk_k, chunk_v) = (hadamard_chunk_k(hd), hadamard_chunk_v(hd));
        p.key.mul(data, normed, &mut s.a, &mut s.mul)?;
        p.value.mul(data, normed, &mut s.b, &mut s.mul)?;
        let tokens = normed.len() / hp.embd;
        for t in 0..tokens {
            self.rotary(first + t, &mut s.rotary);
            for head in 0..hp.kv_heads {
                let at = t * dims.kv_dim + head * hd..t * dims.kv_dim + (head + 1) * hd;
                let key = &mut s.a[at.clone()];
                rms_norm(key, &p.key_norm, hp.eps);
                rotate(key, &s.rotary);
                hadamard_apply(key, chunk_k);
                keys[head].push(first + t, key);
                let value = &mut s.b[at];
                hadamard_apply(value, chunk_v);
                values[head].push(value);
            }
        }
        if read == tokens {
            return Ok(());
        }

        let normed = &normed[read * hp.embd..];
        match &p.query_gate {
            QueryGate::Split(query, gate) => {
                query.mul(data, normed, &mut s.a, &mut s.mul)?;
                gate.mul(data, normed, &mut s.b, &mut s.mul)?;
            }
            QueryGate::Interleaved(both) => {
                both.mul(data, normed, &mut s.conv, &mut s.mul)?;
                s.a.clear();
                s.b.clear();
                for pair in s.conv.chunks_exact(2 * hd) {
                    s.a.extend_from_slice(&pair[..hd]);
                    s.b.extend_from_slice(&pair[hd..]);
                }
            }
        }
        sigmoid_all(&mut s.b);
        let scale = 1.0f32 / (hd as f32).sqrt();
        s.gated.resize(s.a.len(), 0.0);
        for t in read..tokens {
            self.rotary(first + t, &mut s.rotary);
            for head in 0..hp.heads {
                let at = (t - read) * dims.q_dim + head * hd..(t - read) * dims.q_dim + (head + 1) * hd;
                let kv = attn_kv_head(head, hp.heads, hp.kv_heads);
                let query = &mut s.a[at.clone()];
                rms_norm(query, &p.query_norm, hp.eps);
                rotate(query, &s.rotary);
                hadamard_apply(query, chunk_k);
                keys[kv].score(query, first + t + 1, scale, &mut s.scores);
                softmax(&mut s.scores);
                let out = &mut s.gated[at.clone()];
                values[kv].blend(&s.scores, out);
                hadamard_apply(out, chunk_v);
                multiply(out, &s.b[at]);
            }
        }
        p.out.mul(data, &s.gated, &mut s.mixed, &mut s.mul)
    }

    /// Cosine and sine of every rotary pair at one text position. All four
    /// position axes are the token position, so the sections select nothing.
    fn rotary(&self, position: usize, out: &mut Vec<(f32, f32)>) {
        out.clear();
        if !(self.hp.freq_base > 0.0) {
            return;
        }
        let mut angle = position as f32;
        for _ in 0..rotary_dims(&self.hp) / 2 {
            out.push((angle.cos(), angle.sin()));
            angle *= self.rope_ratio;
        }
    }
}

fn rotary_dims(hp: &Hp) -> usize {
    hp.rope_dim.min(hp.head_dim) & !1
}

/// NEOX pairs `(i, i + n/2)`; everything behind the pairs is untouched.
fn rotate(x: &mut [f32], rotary: &[(f32, f32)]) {
    let pairs = rotary.len();
    for (i, &(cos, sin)) in rotary.iter().enumerate() {
        let (a, b) = (x[i], x[i + pairs]);
        x[i] = a * cos - b * sin;
        x[i + pairs] = a * sin + b * cos;
    }
}

#[derive(Default)]
struct Scratch {
    x: Vec<f32>,
    mixed: Vec<f32>,
    a: Vec<f32>,
    b: Vec<f32>,
    beta: Vec<f32>,
    alpha: Vec<f32>,
    conv: Vec<f32>,
    gated: Vec<f32>,
    head: Vec<f32>,
    delta: Vec<f32>,
    exp: Vec<f32>,
    scores: Vec<f32>,
    sums: Vec<f64>,
    rotary: Vec<(f32, f32)>,
    mul: MulScratch,
}

/// RMSNorm of each row of `x`: `(x * scale) * w`, sum in `f64`.
fn rms_norm(out: &mut [f32], w: &[f32], eps: f32) {
    for row in out.chunks_exact_mut(w.len()) {
        let mean = (sum_of_squares(row) / row.len() as f64) as f32;
        norm_scale(row, 1.0f32 / (mean + eps).sqrt(), w);
    }
}

fn sum_of_squares(x: &[f32]) -> f64 {
    let mut sum = 0.0f64;
    for &v in x {
        sum += (v * v) as f64;
    }
    sum
}

multiversion! {
    fn norm_scale(x: &mut [f32], scale: f32, w: &[f32]) {
        for (v, &w) in x.iter_mut().zip(w) {
            *v = (*v * scale) * w;
        }
    }
}

multiversion! {
    fn add_assign(x: &mut [f32], y: &[f32]) {
        for (a, &b) in x.iter_mut().zip(y) {
            *a += b;
        }
    }
}

multiversion! {
    fn add_product(out: &mut [f32], x: &[f32], w: &[f32]) {
        for ((o, &x), &w) in out.iter_mut().zip(x).zip(w) {
            *o += x * w;
        }
    }
}

multiversion! {
    fn multiply(x: &mut [f32], y: &[f32]) {
        for (a, &b) in x.iter_mut().zip(y) {
            *a *= b;
        }
    }
}

multiversion! {
    fn negated(out: &mut [f32], x: &[f32]) {
        for (o, &v) in out.iter_mut().zip(x) {
            *o = -v;
        }
    }
}

multiversion! {
    fn divide_by_one_plus(x: &mut [f32], e: &[f32]) {
        for (v, &e) in x.iter_mut().zip(e) {
            *v /= 1.0 + e;
        }
    }
}

/// `x / (1 + exp(-x))` for every element.
fn silu(x: &mut [f32], exp: &mut Vec<f32>) {
    exp.resize(x.len(), 0.0);
    negated(exp, x);
    exp_in_place(exp);
    divide_by_one_plus(x, exp);
}

/// `1 / (1 + exp(-x))` for every element.
fn sigmoid_all(x: &mut [f32]) {
    for v in x.iter_mut() {
        *v = -*v;
    }
    exp_in_place(x);
    for v in x.iter_mut() {
        *v = 1.0f32 / (1.0 + *v);
    }
}

fn softmax(scores: &mut [f32]) {
    let Some(&first) = scores.first() else { return };
    let max = scores.iter().fold(first, |max, &v| if v > max { v } else { max });
    for v in scores.iter_mut() {
        *v -= max;
    }
    exp_in_place(scores);
    let mut sum = 0.0f32;
    for &v in scores.iter() {
        sum += v;
    }
    for v in scores.iter_mut() {
        *v /= sum;
    }
}

/// First half of a GDN step: `state *= decay`, `sums[j] = state[..][j] . k`.
fn decay_and_read(state: &mut [f32], decay: f32, k: &[f32], sums: &mut [f64]) {
    let dv = sums.len();
    assert_eq!(state.len(), dv * k.len());
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    if wide() {
        // SAFETY: AVX2 and FMA were detected; the shape was just checked.
        done = unsafe { x86::decay_and_read(state, decay, k, sums) };
    }
    sums[done..].fill(0.0);
    for (row, &k) in state.chunks_exact_mut(dv).zip(k) {
        for (s, sum) in row[done..].iter_mut().zip(&mut sums[done..]) {
            *s *= decay;
            *sum += f64::from(*s) * f64::from(k);
        }
    }
}

/// Second half: `state[i][j] += delta[j] * k[i]`, `sums[j] = state[..][j] . q`.
fn write_and_read(state: &mut [f32], delta: &[f32], k: &[f32], q: &[f32], sums: &mut [f64]) {
    let dv = sums.len();
    assert!(state.len() == dv * k.len() && k.len() == q.len() && delta.len() == dv);
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    if wide() {
        // SAFETY: AVX2 and FMA were detected; the shape was just checked.
        done = unsafe { x86::write_and_read(state, delta, k, q, sums) };
    }
    sums[done..].fill(0.0);
    for ((row, &k), &q) in state.chunks_exact_mut(dv).zip(k).zip(q) {
        for ((s, &d), sum) in row[done..].iter_mut().zip(&delta[done..]).zip(&mut sums[done..]) {
            *s += d * k;
            *sum += f64::from(*s) * f64::from(q);
        }
    }
}

/// One Q8_0 block: the scale as the file format would store it, and 32 codes.
#[inline(always)]
fn quantize_block(x: &[f32]) -> (f32, [i8; 32]) {
    let mut amax = 0.0f32;
    for &v in x {
        let a = v.abs();
        if a > amax {
            amax = a;
        }
    }
    let d = amax / 127.0f32;
    let id = if d != 0.0 { 1.0f32 / d } else { 0.0f32 };
    let mut codes = [0i8; 32];
    for (code, &v) in codes.iter_mut().zip(x) {
        // The saturating cast clamps to [-128, 127] and maps NaN to 0.
        *code = (v * id).round() as i8;
    }
    (f16_to_f32(f32_to_f16(d)), codes)
}

impl KeyRows {
    /// Appends the row of `token`, which is the next one.
    fn push(&mut self, token: usize, row: &[f32]) {
        let lane = token % PANEL;
        let blocks = row.len() / 32;
        if lane == 0 {
            self.codes.resize(self.codes.len() + row.len(), [0; PANEL]);
            self.scales.resize(self.scales.len() + blocks, [0.0; PANEL]);
        }
        let (codes, scales) = (self.codes.len() - row.len(), self.scales.len() - blocks);
        for (b, block) in row.chunks_exact(32).enumerate() {
            let (scale, quantized) = quantize_block(block);
            self.scales[scales + b][lane] = scale;
            for (column, code) in self.codes[codes + 32 * b..][..32].iter_mut().zip(quantized) {
                column[lane] = code;
            }
        }
    }

    /// `scores[t] = dot(query, row t) * factor` for the first `tokens` rows.
    fn score(&self, query: &[f32], tokens: usize, factor: f32, scores: &mut Vec<f32>) {
        scores.clear();
        let wide = wide();
        let panels = self.codes.chunks_exact(query.len()).zip(self.scales.chunks_exact(query.len() / 32));
        for (codes, scales) in panels.take(tokens.div_ceil(PANEL)) {
            let mut sums = Sums([0.0; PANEL]);
            score_panel(wide, codes, scales, query, &mut sums);
            let n = PANEL.min(tokens - scores.len());
            scores.extend(sums.0[..n].iter().map(|&sum| sum as f32 * factor));
        }
    }
}

fn score_panel(wide: bool, codes: &[[i8; PANEL]], scales: &[[f32; PANEL]], query: &[f32], sums: &mut Sums) {
    assert!(codes.len() == query.len() && scales.len() * 32 == query.len());
    #[cfg(target_arch = "x86_64")]
    if wide {
        // SAFETY: AVX2 and FMA were detected; the lengths were just checked.
        return unsafe { x86::score_panel(codes, scales, query, sums) };
    }
    let _ = wide;
    for ((codes, scales), query) in codes.chunks_exact(32).zip(scales).zip(query.chunks_exact(32)) {
        for (codes, &q) in codes.iter().zip(query) {
            for ((sum, &code), &scale) in sums.0.iter_mut().zip(codes).zip(scales) {
                *sum += f64::from(q) * f64::from(f32::from(code) * scale);
            }
        }
    }
}

impl ValueRows {
    fn push(&mut self, row: &[f32]) {
        for block in row.chunks_exact(32) {
            let (scale, codes) = quantize_block(block);
            self.codes.push(codes);
            self.scales.push(scale);
        }
    }

    /// `out = sum of weights[t] * row t`, in token order.
    fn blend(&self, weights: &[f32], out: &mut [f32]) {
        let blocks = out.len() / 32;
        for (b, out) in out.chunks_exact_mut(32).enumerate() {
            blend_block(&self.codes, &self.scales, blocks, b, weights, out);
        }
    }
}

fn blend_block(codes: &[[i8; 32]], scales: &[f32], blocks: usize, b: usize, weights: &[f32], out: &mut [f32]) {
    assert!(b < blocks && codes.len() >= weights.len() * blocks && scales.len() >= weights.len() * blocks);
    let mut sums = [0.0f32; 32];
    #[cfg(target_arch = "x86_64")]
    if wide() {
        // SAFETY: AVX2 was detected; the assertion bounds every block read.
        unsafe { x86::blend_block(codes, scales, blocks, b, weights, &mut sums) };
        out.copy_from_slice(&sums);
        return;
    }
    for (t, &w) in weights.iter().enumerate() {
        let (codes, scale) = (&codes[t * blocks + b], scales[t * blocks + b]);
        for (sum, &code) in sums.iter_mut().zip(codes) {
            *sum += w * (f32::from(code) * scale);
        }
    }
    out.copy_from_slice(&sums);
}

/// Run `ids` through the model starting at the cache position; see
/// [`CpuPlan::forward`]. Resolves the model again on every call and keeps no
/// weight copy: hold a [`CpuPlan`] to decode more than one step.
pub fn forward(model: &Model, data: &[u8], cache: &mut CpuCache, ids: &[u32]) -> Result<Vec<f32>> {
    if ids.is_empty() {
        return Err("forward called with no token ids".to_string());
    }
    CpuPlan::unpacked(model, data)?.forward(data, cache, ids)
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::{Column, Sums, PANEL};
    use std::arch::x86_64::*;

    /// Returns how many leading columns were written.
    ///
    /// # Safety
    /// AVX2 is available and `rows.len() == PANEL * out.len()`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn interleave(rows: &[f32], out: &mut [Column]) -> usize {
        let n = out.len();
        let mut at = 0;
        while at + 8 <= n {
            for lane in (0..PANEL).step_by(8) {
                // An 8 x 8 transpose: pairs, quarters, then 128-bit halves.
                let mut r = [_mm256_setzero_ps(); 8];
                for (i, r) in r.iter_mut().enumerate() {
                    *r = _mm256_loadu_ps(rows.as_ptr().add((lane + i) * n + at));
                }
                let mut q = [_mm256_setzero_ps(); 8];
                for i in (0..8).step_by(4) {
                    let (a, b) = (_mm256_unpacklo_ps(r[i], r[i + 1]), _mm256_unpackhi_ps(r[i], r[i + 1]));
                    let (c, d) = (_mm256_unpacklo_ps(r[i + 2], r[i + 3]), _mm256_unpackhi_ps(r[i + 2], r[i + 3]));
                    q[i] = _mm256_shuffle_ps::<0x44>(a, c);
                    q[i + 1] = _mm256_shuffle_ps::<0xee>(a, c);
                    q[i + 2] = _mm256_shuffle_ps::<0x44>(b, d);
                    q[i + 3] = _mm256_shuffle_ps::<0xee>(b, d);
                }
                for i in 0..4 {
                    let low = _mm256_permute2f128_ps::<0x20>(q[i], q[i + 4]);
                    let high = _mm256_permute2f128_ps::<0x31>(q[i], q[i + 4]);
                    _mm256_storeu_ps(out[at + i].0.as_mut_ptr().add(lane), low);
                    _mm256_storeu_ps(out[at + 4 + i].0.as_mut_ptr().add(lane), high);
                }
            }
            at += 8;
        }
        at
    }

    /// One vector: all eight registers of the panel advance together.
    ///
    /// # Safety
    /// AVX2 and FMA are available and `x.len() == columns.len()`.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn one(columns: &[Column], x: &[f64], sums: &mut Sums) {
        let out = sums.0.as_mut_ptr();
        let mut acc = [_mm256_setzero_pd(); 8];
        for (i, a) in acc.iter_mut().enumerate() {
            *a = _mm256_load_pd(out.add(4 * i));
        }
        for (column, x) in columns.iter().zip(x) {
            let (w, x) = (column.0.as_ptr(), _mm256_broadcast_sd(x));
            for (i, a) in acc.iter_mut().enumerate() {
                *a = _mm256_fmadd_pd(_mm256_cvtps_pd(_mm_load_ps(w.add(4 * i))), x, *a);
            }
        }
        for (i, &a) in acc.iter().enumerate() {
            _mm256_store_pd(out.add(4 * i), a);
        }
    }

    /// `T` vectors, eight rows at a time.
    ///
    /// # Safety
    /// AVX2 and FMA are available, `sums.len() == T` and
    /// `x.len() == T * columns.len()`.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn several<const T: usize>(columns: &[Column], x: &[f64], sums: &mut [Sums]) {
        for lane in (0..PANEL).step_by(8) {
            let mut acc = [[_mm256_setzero_pd(); 2]; T];
            for (a, s) in acc.iter_mut().zip(sums.iter()) {
                let s = s.0.as_ptr().add(lane);
                *a = [_mm256_load_pd(s), _mm256_load_pd(s.add(4))];
            }
            let mut x = x.as_ptr();
            for column in columns {
                let w = column.0.as_ptr().add(lane);
                let low = _mm256_cvtps_pd(_mm_load_ps(w));
                let high = _mm256_cvtps_pd(_mm_load_ps(w.add(4)));
                for (t, a) in acc.iter_mut().enumerate() {
                    let x = _mm256_broadcast_sd(&*x.add(t));
                    a[0] = _mm256_fmadd_pd(low, x, a[0]);
                    a[1] = _mm256_fmadd_pd(high, x, a[1]);
                }
                x = x.add(T);
            }
            for (a, s) in acc.iter().zip(sums.iter_mut()) {
                let s = s.0.as_mut_ptr().add(lane);
                _mm256_store_pd(s, a[0]);
                _mm256_store_pd(s.add(4), a[1]);
            }
        }
    }

    /// # Safety
    /// AVX2 and FMA are available, `codes.len() == query.len()` and
    /// `scales.len() * 32 == query.len()`.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn score_panel(codes: &[[i8; PANEL]], scales: &[[f32; PANEL]], query: &[f32], sums: &mut Sums) {
        let mut acc = [_mm256_setzero_pd(); 8];
        for ((codes, scales), query) in codes.chunks_exact(32).zip(scales).zip(query.chunks_exact(32)) {
            for (codes, &q) in codes.iter().zip(query) {
                let q = _mm256_set1_pd(f64::from(q));
                for i in 0..4 {
                    let code = _mm256_cvtepi8_epi32(_mm_loadl_epi64(codes.as_ptr().add(8 * i).cast()));
                    let scale = _mm256_loadu_ps(scales.as_ptr().add(8 * i));
                    let value = _mm256_mul_ps(_mm256_cvtepi32_ps(code), scale);
                    let low = _mm256_cvtps_pd(_mm256_castps256_ps128(value));
                    let high = _mm256_cvtps_pd(_mm256_extractf128_ps::<1>(value));
                    acc[2 * i] = _mm256_fmadd_pd(q, low, acc[2 * i]);
                    acc[2 * i + 1] = _mm256_fmadd_pd(q, high, acc[2 * i + 1]);
                }
            }
        }
        for (i, &a) in acc.iter().enumerate() {
            _mm256_store_pd(sums.0.as_mut_ptr().add(4 * i), a);
        }
    }

    /// # Safety
    /// AVX2 is available and `codes` and `scales` hold `blocks` entries for
    /// every weight, with `b < blocks`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn blend_block(codes: &[[i8; 32]], scales: &[f32], blocks: usize, b: usize, weights: &[f32], sums: &mut [f32; 32]) {
        let mut acc = [_mm256_setzero_ps(); 4];
        for (t, w) in weights.iter().enumerate() {
            let (codes, scale) = (codes.as_ptr().add(t * blocks + b), scales.as_ptr().add(t * blocks + b));
            let (w, scale) = (_mm256_broadcast_ss(w), _mm256_broadcast_ss(&*scale));
            for (i, a) in acc.iter_mut().enumerate() {
                let code = _mm256_cvtepi8_epi32(_mm_loadl_epi64(codes.cast::<i8>().add(8 * i).cast()));
                let value = _mm256_mul_ps(_mm256_cvtepi32_ps(code), scale);
                *a = _mm256_add_ps(*a, _mm256_mul_ps(w, value));
            }
        }
        for (i, &a) in acc.iter().enumerate() {
            _mm256_storeu_ps(sums.as_mut_ptr().add(8 * i), a);
        }
    }

    /// Returns how many leading v-dims were computed.
    ///
    /// # Safety
    /// AVX2 and FMA are available and `state.len() == k.len() * sums.len()`.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn decay_and_read(state: &mut [f32], decay: f32, k: &[f32], sums: &mut [f64]) -> usize {
        let (dv, decay) = (sums.len(), _mm256_set1_ps(decay));
        let mut at = 0;
        while at + PANEL <= dv {
            let mut acc = [_mm256_setzero_pd(); 8];
            for (i, &k) in k.iter().enumerate() {
                let (row, k) = (state.as_mut_ptr().add(i * dv + at), _mm256_set1_pd(f64::from(k)));
                for g in 0..4 {
                    let s = _mm256_mul_ps(_mm256_loadu_ps(row.add(8 * g)), decay);
                    _mm256_storeu_ps(row.add(8 * g), s);
                    add_products(&mut acc, g, s, k);
                }
            }
            store(&acc, sums.as_mut_ptr().add(at));
            at += PANEL;
        }
        at
    }

    /// Returns how many leading v-dims were computed.
    ///
    /// # Safety
    /// AVX2 and FMA are available, `state.len() == k.len() * sums.len()`,
    /// `q.len() == k.len()` and `delta.len() == sums.len()`.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn write_and_read(state: &mut [f32], delta: &[f32], k: &[f32], q: &[f32], sums: &mut [f64]) -> usize {
        let dv = sums.len();
        let mut at = 0;
        while at + PANEL <= dv {
            let mut acc = [_mm256_setzero_pd(); 8];
            for (i, (k, &q)) in k.iter().zip(q).enumerate() {
                let row = state.as_mut_ptr().add(i * dv + at);
                let (k, q) = (_mm256_broadcast_ss(k), _mm256_set1_pd(f64::from(q)));
                for g in 0..4 {
                    let change = _mm256_mul_ps(_mm256_loadu_ps(delta.as_ptr().add(at + 8 * g)), k);
                    let s = _mm256_add_ps(_mm256_loadu_ps(row.add(8 * g)), change);
                    _mm256_storeu_ps(row.add(8 * g), s);
                    add_products(&mut acc, g, s, q);
                }
            }
            store(&acc, sums.as_mut_ptr().add(at));
            at += PANEL;
        }
        at
    }

    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn add_products(acc: &mut [__m256d; 8], g: usize, s: __m256, x: __m256d) {
        let (low, high) = (_mm256_castps256_ps128(s), _mm256_extractf128_ps::<1>(s));
        acc[2 * g] = _mm256_fmadd_pd(_mm256_cvtps_pd(low), x, acc[2 * g]);
        acc[2 * g + 1] = _mm256_fmadd_pd(_mm256_cvtps_pd(high), x, acc[2 * g + 1]);
    }

    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn store(acc: &[__m256d; 8], out: *mut f64) {
        for (i, &a) in acc.iter().enumerate() {
            _mm256_storeu_pd(out.add(4 * i), a);
        }
    }
}
