// SPDX-License-Identifier: Apache-2.0
//! The scalar kernels of this crate, computed several rows at a time.
//!
//! Every result is bit-identical to the scalar definition. A sum that is
//! defined as "add from left to right" cannot use SIMD inside one row, but
//! independent rows can sit side by side in one register: each lane then
//! performs exactly the additions of its own row, in that row's order.
//! Weights are therefore stored in panels of [`PANEL`] interleaved rows.
//!
//! x86-64 machines with AVX2 and FMA use the `x86` kernels, chosen at run
//! time. Every other machine runs the same loops in portable Rust.

use super::row_count;

/// Rows interleaved in one panel.
pub const PANEL: usize = 32;

/// One column of one panel: element `j` of `PANEL` consecutive rows.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Column([f32; PANEL]);

/// True when the AVX2 + FMA kernels may be called on this machine.
#[inline]
pub fn wide() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Compiles one safe body twice, for the build's baseline and for AVX2, and
/// calls the second where the machine has it. Rust never contracts `a * b + c`
/// into a fused operation, so both give the same bits.
#[macro_export]
macro_rules! multiversion {
    ($(#[$meta:meta])* $vis:vis fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $body:block) => {
        $(#[$meta])*
        $vis fn $name($($arg: $ty),*) {
            #[inline(always)]
            fn body($($arg: $ty),*) $body
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2,fma")]
                unsafe fn avx2($($arg: $ty),*) { body($($arg),*) }
                if $crate::simd::wide() {
                    // SAFETY: `wide` has just detected both features.
                    return unsafe { avx2($($arg),*) };
                }
            }
            body($($arg),*)
        }
    };
}

/// A row-major matrix stored as panels of interleaved rows. Rows can be
/// appended one by one, which is how the K cache grows.
pub struct PackedRows {
    columns: Vec<Column>,
    rows: usize,
    cols: usize,
}

impl PackedRows {
    /// An empty matrix whose rows have `cols` elements.
    pub fn new(cols: usize) -> Self {
        Self { columns: Vec::new(), rows: 0, cols }
    }

    /// Packs a row-major matrix.
    pub fn from_rows(weight: &[f32], cols: usize) -> Result<Self, String> {
        let rows = row_count(weight, cols)?;
        let mut packed = Self::new(cols);
        packed.columns.reserve_exact(rows.div_ceil(PANEL) * cols);
        for row in weight.chunks_exact(cols) {
            packed.push(row);
        }
        Ok(packed)
    }

    /// Appends one row.
    pub fn push(&mut self, row: &[f32]) {
        assert_eq!(row.len(), self.cols, "packed row length");
        let lane = self.rows % PANEL;
        if lane == 0 {
            self.columns.resize(self.columns.len() + self.cols, Column([0.0; PANEL]));
        }
        let start = self.columns.len() - self.cols;
        for (column, &value) in self.columns[start..].iter_mut().zip(row) {
            column.0[lane] = value;
        }
        self.rows += 1;
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// `out[t][r] = dot(row r, inputs[t])` for the first `rows` rows and for
    /// each of the row-major `inputs`, each sum taken from left to right.
    pub fn mul(&self, rows: usize, inputs: &[f32], out: &mut [f32]) -> Result<(), String> {
        let cols = self.cols;
        let tokens = row_count(inputs, cols)?;
        if rows > self.rows || tokens.checked_mul(rows) != Some(out.len()) {
            return Err("matvec shape mismatch".to_string());
        }
        if rows == 0 {
            return Ok(());
        }
        let wide = wide();
        for (p, panels) in self.columns[..rows.div_ceil(PANEL) * cols].chunks(2 * cols).enumerate() {
            let first = 2 * p * PANEL;
            // Two vectors share one panel; a single vector takes two panels.
            // Both keep eight sums in flight, enough to hide the latency.
            let mut t = 0;
            while t < tokens {
                let pair = t + 1 < tokens;
                let x = &inputs[t * cols..(t + 1 + usize::from(pair)) * cols];
                if pair {
                    for (q, panel) in panels.chunks_exact(cols).enumerate() {
                        let mut sums = [Column([0.0; PANEL]); 2];
                        panel_times_two(wide, panel, x, &mut sums);
                        let at = first + q * PANEL;
                        let n = PANEL.min(rows - at);
                        out[t * rows + at..][..n].copy_from_slice(&sums[0].0[..n]);
                        out[(t + 1) * rows + at..][..n].copy_from_slice(&sums[1].0[..n]);
                    }
                } else {
                    let mut sums = [Column([0.0; PANEL]); 2];
                    panels_times_one(wide, panels, x, &mut sums);
                    for (q, sum) in sums.iter().enumerate().take(panels.len() / cols) {
                        let at = first + q * PANEL;
                        let n = PANEL.min(rows - at);
                        out[t * rows + at..][..n].copy_from_slice(&sum.0[..n]);
                    }
                }
                t += 1 + usize::from(pair);
            }
        }
        Ok(())
    }
}

/// One panel times two vectors stored one after the other in `x`.
#[inline]
fn panel_times_two(wide: bool, panel: &[Column], x: &[f32], sums: &mut [Column; 2]) {
    assert_eq!(x.len(), 2 * panel.len());
    #[cfg(target_arch = "x86_64")]
    if wide {
        // SAFETY: AVX2 was detected and the lengths were just checked.
        return unsafe { x86::panel_times_two(panel, x, sums) };
    }
    let _ = wide;
    let (a, b) = x.split_at(panel.len());
    for ((column, &a), &b) in panel.iter().zip(a).zip(b) {
        for lane in 0..PANEL {
            sums[0].0[lane] += column.0[lane] * a;
            sums[1].0[lane] += column.0[lane] * b;
        }
    }
}

/// One or two consecutive panels times one vector.
#[inline]
fn panels_times_one(wide: bool, panels: &[Column], x: &[f32], sums: &mut [Column; 2]) {
    assert!(panels.len() == x.len() || panels.len() == 2 * x.len());
    #[cfg(target_arch = "x86_64")]
    if wide {
        // SAFETY: AVX2 was detected and the lengths were just checked.
        return unsafe { x86::panels_times_one(panels, x, sums) };
    }
    let _ = wide;
    for (panel, sum) in panels.chunks_exact(x.len()).zip(sums) {
        for (column, &x) in panel.iter().zip(x) {
            for lane in 0..PANEL {
                sum.0[lane] += column.0[lane] * x;
            }
        }
    }
}

/// `out[i] = sum over t of weights[t] * rows[t * stride + i]`, added in row
/// order from `0.0`.
pub fn weighted_row_sum(weights: &[f32], rows: &[f32], stride: usize, out: &mut [f32]) {
    out.fill(0.0);
    if weights.is_empty() || out.is_empty() {
        return;
    }
    let end = (weights.len() - 1)
        .checked_mul(stride)
        .and_then(|base| base.checked_add(out.len()));
    assert!(out.len() <= stride && end.is_some_and(|n| n <= rows.len()));
    #[cfg(target_arch = "x86_64")]
    let done = if wide() {
        // SAFETY: AVX2 was detected. The checked end bounds every row read.
        unsafe { x86::weighted_row_sum(weights, rows, stride, out) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let done = 0;
    if done == out.len() {
        return;
    }
    for (t, &w) in weights.iter().enumerate() {
        for (sum, &v) in out[done..].iter_mut().zip(&rows[t * stride + done..]) {
            *sum += w * v;
        }
    }
}

/// `x[i] = x[i].exp()`, with the bits of this machine's own `f32::exp`.
pub fn exp_in_place(x: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    if exp_matches_libm() {
        // SAFETY: exp_matches_libm requires AVX2 and FMA before caching success.
        return unsafe { x86::exp_in_place(x) };
    }
    for value in x {
        *value = value.exp();
    }
}

/// Inputs on which close relatives of glibc's `expf` give another last bit:
/// the first two for the variant without FMA (the only two such inputs below
/// 88 in magnitude), the others for a correctly rounded function.
#[cfg(any(test, target_arch = "x86_64"))]
const EXP_WITNESSES: [u32; 10] = [
    0x4202_422f, 0xc27c_65d9, 0x37ff_7f01, 0x38ad_9e29, 0xb8ca_127e,
    0xb8e0_9314, 0x38e6_9cc1, 0xba5a_0534, 0x3a5a_24c2, 0xba5a_714b,
];

/// The vector `exp` follows glibc's `expf` (its FMA variant) operation by
/// operation. On a machine whose libm answers the witnesses differently the
/// scalar call is kept.
#[cfg(target_arch = "x86_64")]
fn exp_matches_libm() -> bool {
    use std::sync::OnceLock;
    static MATCHES: OnceLock<bool> = OnceLock::new();
    *MATCHES.get_or_init(|| {
        if !wide() {
            return false;
        }
        let mut got = EXP_WITNESSES.map(f32::from_bits);
        let want = got.map(|x| std::hint::black_box(x).exp().to_bits());
        // SAFETY: AVX2 and FMA were detected.
        unsafe { x86::exp_in_place(&mut got) };
        got.map(f32::to_bits) == want
    })
}

multiversion! {
    /// `gate[i] = silu(gate[i]) * up[i]`; `negated` receives `exp(-gate[i])`.
    fn silu_times(gate: &mut [f32], negated: &[f32], up: &[f32]) {
        for ((g, &e), &u) in gate.iter_mut().zip(negated).zip(up) {
            *g = (*g / (1.0 + e)) * u;
        }
    }
}

multiversion! {
    fn negate(out: &mut [f32], x: &[f32]) {
        for (o, &v) in out.iter_mut().zip(x) {
            *o = -v;
        }
    }
}

/// SwiGLU product, `gate[i] = silu(gate[i]) * up[i]`.
pub fn swiglu_mul(gate: &mut [f32], up: &[f32], scratch: &mut Vec<f32>) {
    scratch.resize(gate.len(), 0.0);
    negate(scratch, gate);
    exp_in_place(scratch);
    silu_times(gate, scratch, up);
}

multiversion! {
    fn subtract(x: &mut [f32], amount: f32) {
        for value in x {
            *value -= amount;
        }
    }
}

multiversion! {
    fn scale(x: &mut [f32], factor: f32) {
        for value in x {
            *value *= factor;
        }
    }
}

/// Multiplies by `factor`, then applies the softmax of the scalar kernels.
pub fn scaled_softmax(scores: &mut [f32], factor: f32) {
    if scores.is_empty() {
        return;
    }
    scale(scores, factor);
    let mut max = f32::NEG_INFINITY;
    for &value in scores.iter() {
        if value > max {
            max = value;
        }
    }
    subtract(scores, max);
    exp_in_place(scores);
    let mut sum = 0.0f32;
    for &value in scores.iter() {
        sum += value;
    }
    scale(scores, 1.0 / sum);
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::{Column, PANEL};
    use std::arch::x86_64::*;

    /// # Safety
    /// AVX2 is available and `x.len() == 2 * panel.len()`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn panel_times_two(panel: &[Column], x: &[f32], sums: &mut [Column; 2]) {
        let mut acc = [_mm256_setzero_ps(); 8];
        let (a, b) = x.split_at(panel.len());
        for ((column, a), b) in panel.iter().zip(a).zip(b) {
            let (a, b) = (_mm256_broadcast_ss(a), _mm256_broadcast_ss(b));
            let w = column.0.as_ptr();
            for i in 0..4 {
                let w = _mm256_load_ps(w.add(8 * i));
                acc[i] = _mm256_add_ps(acc[i], _mm256_mul_ps(w, a));
                acc[4 + i] = _mm256_add_ps(acc[4 + i], _mm256_mul_ps(w, b));
            }
        }
        store(&acc, sums);
    }

    /// # Safety
    /// AVX2 is available and `panels` holds one or two panels of `x.len()`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn panels_times_one(panels: &[Column], x: &[f32], sums: &mut [Column; 2]) {
        let mut acc = [_mm256_setzero_ps(); 8];
        let (first, second) = panels.split_at(x.len());
        if second.is_empty() {
            for (column, x) in first.iter().zip(x) {
                let (x, w) = (_mm256_broadcast_ss(x), column.0.as_ptr());
                for i in 0..4 {
                    acc[i] = _mm256_add_ps(acc[i], _mm256_mul_ps(_mm256_load_ps(w.add(8 * i)), x));
                }
            }
        } else {
            for ((c0, c1), x) in first.iter().zip(second).zip(x) {
                let x = _mm256_broadcast_ss(x);
                let (w0, w1) = (c0.0.as_ptr(), c1.0.as_ptr());
                for i in 0..4 {
                    acc[i] = _mm256_add_ps(acc[i], _mm256_mul_ps(_mm256_load_ps(w0.add(8 * i)), x));
                    acc[4 + i] =
                        _mm256_add_ps(acc[4 + i], _mm256_mul_ps(_mm256_load_ps(w1.add(8 * i)), x));
                }
            }
        }
        store(&acc, sums);
    }

    #[target_feature(enable = "avx2")]
    unsafe fn store(acc: &[__m256; 8], sums: &mut [Column; 2]) {
        for (i, &v) in acc.iter().enumerate() {
            _mm256_store_ps(sums[i / 4].0.as_mut_ptr().add(8 * (i % 4)), v);
        }
    }

    /// Returns how many leading elements of `out` were computed.
    ///
    /// # Safety
    /// AVX2 is available, `weights` is not empty and every
    /// `rows[t * stride..][..out.len()]` is in bounds.
    #[target_feature(enable = "avx2")]
    pub unsafe fn weighted_row_sum(weights: &[f32], rows: &[f32], stride: usize, out: &mut [f32]) -> usize {
        let mut at = 0;
        while at + PANEL <= out.len() {
            let mut acc = [_mm256_setzero_ps(); 4];
            for (t, w) in weights.iter().enumerate() {
                let (w, row) = (_mm256_broadcast_ss(w), rows.as_ptr().add(t * stride + at));
                for i in 0..4 {
                    acc[i] = _mm256_add_ps(acc[i], _mm256_mul_ps(w, _mm256_loadu_ps(row.add(8 * i))));
                }
            }
            for i in 0..4 {
                _mm256_storeu_ps(out.as_mut_ptr().add(at + 8 * i), acc[i]);
            }
            at += PANEL;
        }
        at
    }

    /// `2^(i/32)` as bits, minus `i << 47` (glibc `__exp2f_data.tab`).
    static EXP2_TABLE: [u64; 32] = [
        0x3ff0000000000000, 0x3fefd9b0d3158574, 0x3fefb5586cf9890f, 0x3fef9301d0125b51,
        0x3fef72b83c7d517b, 0x3fef54873168b9aa, 0x3fef387a6e756238, 0x3fef1e9df51fdee1,
        0x3fef06fe0a31b715, 0x3feef1a7373aa9cb, 0x3feedea64c123422, 0x3feece086061892d,
        0x3feebfdad5362a27, 0x3feeb42b569d4f82, 0x3feeab07dd485429, 0x3feea47eb03a5585,
        0x3feea09e667f3bcd, 0x3fee9f75e8ec5f74, 0x3feea11473eb0187, 0x3feea589994cce13,
        0x3feeace5422aa0db, 0x3feeb737b0cdc5e5, 0x3feec49182a3f090, 0x3feed503b23e255d,
        0x3feee89f995ad3ad, 0x3feeff76f2fb5e47, 0x3fef199bdd85529c, 0x3fef3720dcef9069,
        0x3fef5818dcfba487, 0x3fef7c97337b9b5f, 0x3fefa4afa2a490da, 0x3fefd0765b6e4540,
    ];

    /// glibc's `expf` for four lanes with `|x| < 88`.
    #[target_feature(enable = "avx2,fma")]
    unsafe fn exp_lanes(x: __m128) -> __m128 {
        let xd = _mm256_cvtps_pd(x);
        let inv_ln2 = _mm256_castsi256_pd(_mm256_set1_epi64x(0x4047_1547_652b_82fe)); // 32 / ln 2
        let shift = _mm256_castsi256_pd(_mm256_set1_epi64x(0x4338_0000_0000_0000)); // 1.5 * 2^52
        let c0 = _mm256_castsi256_pd(_mm256_set1_epi64x(0x3ebc_6af8_4b91_2394));
        let c1 = _mm256_castsi256_pd(_mm256_set1_epi64x(0x3f2e_bfce_50fa_c4f3));
        let c2 = _mm256_castsi256_pd(_mm256_set1_epi64x(0x3f96_2e42_ff0c_52d6));
        let kd = _mm256_fmadd_pd(inv_ln2, xd, shift);
        let ki = _mm256_castpd_si256(kd);
        let r = _mm256_fmsub_pd(inv_ln2, xd, _mm256_sub_pd(kd, shift));
        let index = _mm256_and_si256(ki, _mm256_set1_epi64x(31));
        let table = _mm256_i64gather_epi64::<8>(EXP2_TABLE.as_ptr().cast(), index);
        let s = _mm256_castsi256_pd(_mm256_add_epi64(table, _mm256_slli_epi64::<47>(ki)));
        let z = _mm256_fmadd_pd(c0, r, c1);
        let y = _mm256_fmadd_pd(c2, r, _mm256_set1_pd(1.0));
        let y = _mm256_fmadd_pd(z, _mm256_mul_pd(r, r), y);
        _mm256_cvtpd_ps(_mm256_mul_pd(y, s))
    }

    /// # Safety
    /// AVX2 and FMA are available.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn exp_in_place(x: &mut [f32]) {
        let limit = _mm256_set1_ps(88.0);
        let magnitude = _mm256_castsi256_ps(_mm256_set1_epi32(0x7fff_ffff));
        let mut groups = x.chunks_exact_mut(8);
        for group in &mut groups {
            let v = _mm256_loadu_ps(group.as_ptr());
            let inside = _mm256_cmp_ps::<_CMP_LT_OQ>(_mm256_and_ps(v, magnitude), limit);
            if _mm256_movemask_ps(inside) == 0xff {
                let low = exp_lanes(_mm256_castps256_ps128(v));
                let high = exp_lanes(_mm256_extractf128_ps::<1>(v));
                _mm256_storeu_ps(group.as_mut_ptr(), _mm256_set_m128(high, low));
            } else {
                // Overflow, underflow and NaN stay with libm.
                for value in group {
                    *value = value.exp();
                }
            }
        }
        for value in groups.into_remainder() {
            *value = value.exp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{attention_step, dot, matvec, swiglu_mul as scalar_swiglu_mul};

    fn draws(mut seed: u64) -> impl Iterator<Item = (u64, f64)> {
        std::iter::from_fn(move || {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            Some((z, (z >> 11) as f64 / 9_007_199_254_740_992.0 * 2.0 - 1.0))
        })
    }

    fn numbers(n: usize, seed: u64) -> Vec<f32> {
        draws(seed).take(n).map(|(z, unit)| {
            if z % 61 == 0 { -0.0 } else { (unit * 10f64.powi((z % 9) as i32 - 6)) as f32 }
        }).collect()
    }

    fn bits(x: &[f32]) -> Vec<u32> {
        x.iter().map(|v| v.to_bits()).collect()
    }

    fn compare(w: &[f32], cols: usize, x: &[f32]) {
        let rows = w.len() / cols;
        let packed = PackedRows::from_rows(w, cols).unwrap();
        for used in [rows, rows.div_ceil(2)] {
            let mut out = vec![0.; x.len() / cols * used];
            packed.mul(used, x, &mut out).unwrap();
            for (input, got) in x.chunks_exact(cols).zip(out.chunks_exact(used)) {
                let mut scalar = vec![0.; used];
                matvec(&w[..used * cols], input, &mut scalar).unwrap();
                assert_eq!(bits(got), bits(&scalar));
                for (&v, row) in got.iter().zip(w.chunks_exact(cols)) {
                    assert_eq!(v.to_bits(), dot(row, input).to_bits(), "{rows}x{cols}");
                }
            }
            // Exercise portable arithmetic even on AVX2 hosts.
            let n = used.min(PANEL);
            let mut sums = [Column([0.; PANEL]); 2];
            panels_times_one(false, &packed.columns[..cols], &x[..cols], &mut sums);
            assert_eq!(bits(&sums[0].0[..n]), bits(&out[..n]));
            if x.len() > cols {
                let mut sums = [Column([0.; PANEL]); 2];
                panel_times_two(false, &packed.columns[..cols], &x[..2 * cols], &mut sums);
                assert_eq!(bits(&sums[1].0[..n]), bits(&out[used..used+n]));
            }
        }
    }

    #[test]
    fn packed_product_has_the_bits_of_scalar_dot() {
        for (rows, cols) in [(1, 1), (3, 7), (4, 16), (5, 17), (13, 128), (64, 512)] {
            let seed = 0x1234_5678_9abc_def0 ^ ((rows as u64) << 16) ^ cols as u64;
            let mut values = draws(seed).map(|(_, unit)| unit as f32);
            let w = values.by_ref().take(rows * cols).collect::<Vec<_>>();
            compare(&w, cols, &values.take(cols).collect::<Vec<_>>());
        }
        for (rows, cols) in [(1, 1), (3, 7), (31, 5), (32, 16), (33, 17), (64, 128), (97, 48), (360, 128)] {
            let w = numbers(rows * cols, 7 + rows as u64);
            compare(&w, cols, &numbers(cols, 5));
            for tokens in [1, 2, 3, 6] {
                compare(&w, cols, &numbers(tokens * cols, 99 + tokens as u64));
            }
        }
        let packed = PackedRows::from_rows(&[1.0; 6], 3).unwrap();
        assert!(packed.mul(3, &[1.0; 3], &mut [0.0; 3]).is_err());
        assert!(packed.mul(2, &[1.0; 4], &mut [0.0; 2]).is_err());
        assert!(PackedRows::from_rows(&[1.0; 5], 3).is_err());
        assert!(matvec(&[1.; 5], &[1.; 3], &mut [0.; 2]).is_err());
        assert!(matvec(&[], &[], &mut []).is_err());
        assert!(PackedRows::from_rows(&[], 0).is_err());
    }

    #[test]
    fn attention_pieces_have_the_bits_of_attention_step() {
        for &(heads, head_dim, steps) in &[(2usize, 32usize, 1usize), (4, 32, 33), (3, 40, 70), (1, 6, 9)] {
            let dim = heads * head_dim;
            let q = numbers(dim, 1);
            let (k, v) = (numbers(steps * dim, 2), numbers(steps * dim, 3));
            let factor = 1.0 / (head_dim as f32).sqrt();
            let (mut scores, mut want) = (vec![0.0; steps], vec![0.0; dim]);
            attention_step(&q, &k, &v, &mut scores, &mut want, heads, heads, head_dim, dim, factor, steps - 1);
            for head in 0..heads {
                let at = head * head_dim;
                let mut packed = PackedRows::new(head_dim);
                for t in 0..steps {
                    packed.push(&k[t * dim + at..][..head_dim]);
                }
                packed.mul(steps, &q[at..at + head_dim], &mut scores).unwrap();
                scaled_softmax(&mut scores, factor);
                let mut out = vec![0.0; head_dim];
                weighted_row_sum(&scores, &v[at..], dim, &mut out);
                assert_eq!(bits(&out), bits(&want[at..at + head_dim]), "{heads}x{head_dim} {steps}");
            }
        }
    }

    #[test]
    fn exp_and_swiglu_have_the_bits_of_libm() {
        let mut x: Vec<f32> = (0..=u32::MAX).step_by(65_521).map(f32::from_bits).collect();
        x.extend(EXP_WITNESSES.map(f32::from_bits));
        x.extend(numbers(4099, 11).iter().map(|v| v * 30.0));
        let want: Vec<f32> = x.iter().map(|v| v.exp()).collect();
        let mut got = x.clone();
        exp_in_place(&mut got);
        for ((a, b), x) in got.iter().zip(&want).zip(&x) {
            assert!(a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan(), "exp({x:?})");
        }
        let (mut a, up) = (numbers(1003, 21), numbers(1003, 22));
        let mut b = a.clone();
        scalar_swiglu_mul(&mut a, &up);
        swiglu_mul(&mut b, &up, &mut Vec::new());
        assert_eq!(bits(&a), bits(&b));
    }

    /// Every one of the 2^32 inputs. A minute or less in a release build:
    /// `cargo test --release -p neon-decode-keepsake-math -- --ignored`.
    #[test]
    #[ignore]
    fn exp_has_the_bits_of_libm_on_every_input() {
        #[cfg(target_arch = "x86_64")]
        println!("vector exp in use: {}", wide() && exp_matches_libm());
        let mut x = vec![0.0f32; 1 << 16];
        for high in 0..1u32 << 16 {
            for (low, v) in x.iter_mut().enumerate() {
                *v = f32::from_bits(high << 16 | low as u32);
            }
            exp_in_place(&mut x);
            for (low, v) in x.iter().enumerate() {
                let want = f32::from_bits(high << 16 | low as u32).exp();
                assert!(v.to_bits() == want.to_bits() || v.is_nan() && want.is_nan(), "{high:04x}{low:04x}");
            }
        }
    }
}
