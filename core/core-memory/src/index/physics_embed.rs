//! Stateless text vectors for the Store, and corpus-adaptive search in memory.
//!
//! Only a single place and level of unrestricted rows may share statistics.
//! All three retrieval methods use the same admission path, before even the
//! first covariance or query projection is computed (F-T1-09).

use super::Embedder;
use core_base::fingerprint::Id;
use core_rows::scope::{Moment, Place};
use core_rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

pub const FWHT_DIM: usize = 512;
pub const PHYSICS_EMBED_SPACE_NAME: &str = "oneiron.embed.physics_v1";
pub const PHYSICS_EMBED_DEFAULT_DIM: usize = 256;

pub fn physics_embed_space() -> Id {
    Id::of(
        super::vector::PURPOSE_SPACE,
        &[PHYSICS_EMBED_SPACE_NAME.as_bytes()],
    )
}

fn dimensions(dim: usize) -> usize {
    dim.clamp(64, FWHT_DIM).next_power_of_two()
}

/// No corpus state: a stored vector depends only on its own text and space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltInPhysicsEmbedder {
    dim: usize,
}

impl Default for BuiltInPhysicsEmbedder {
    fn default() -> Self {
        Self::new()
    }
}

impl BuiltInPhysicsEmbedder {
    pub fn new() -> Self {
        Self {
            dim: PHYSICS_EMBED_DEFAULT_DIM,
        }
    }

    pub fn with_dim(dim: usize) -> Self {
        Self {
            dim: dimensions(dim),
        }
    }
}

impl Embedder for BuiltInPhysicsEmbedder {
    fn space(&self) -> Id {
        if self.dim == PHYSICS_EMBED_DEFAULT_DIM {
            physics_embed_space()
        } else {
            Id::of(
                super::vector::PURPOSE_SPACE,
                &[PHYSICS_EMBED_SPACE_NAME.as_bytes(), &self.dim.to_le_bytes()],
            )
        }
    }

    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        if text.trim().is_empty() {
            return None;
        }
        let raw = encode_raw_spinor(text, &BTreeMap::new(), self.dim);
        let vector = unit_f32(raw);
        (!vector.is_empty() && vector.iter().all(|x| x.is_finite())).then_some(vector)
    }

    fn embed_question(&self, question: &str, _within_ms: u64) -> Option<Vec<f32>> {
        self.embed(question)
    }

    fn progress(&self) -> Option<u64> {
        Some(0)
    }
}

fn unit_f32(values: impl IntoIterator<Item = f64>) -> Vec<f32> {
    let mut out: Vec<_> = values.into_iter().map(|v| v as f32).collect();
    let norm = out.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut out {
            *v /= norm;
        }
    }
    out
}

const STOP_ASCII: &[&str] = &[
    "a", "about", "above", "after", "again", "all", "also", "an", "and", "any", "are", "as", "at",
    "be", "been", "before", "being", "below", "between", "both", "but", "by", "can", "could",
    "did", "do", "does", "doing", "down", "during", "each", "few", "for", "from", "further", "had",
    "has", "have", "he", "her", "here", "him", "his", "how", "i", "if", "in", "into", "is", "it",
    "its", "just", "me", "might", "more", "most", "must", "my", "no", "nor", "not", "now", "of",
    "off", "on", "once", "only", "or", "other", "our", "out", "over", "own", "please", "same",
    "she", "should", "so", "some", "still", "such", "tell", "than", "that", "the", "their", "them",
    "then", "there", "these", "they", "this", "those", "through", "to", "too", "under", "up",
    "very", "want", "was", "we", "were", "what", "when", "where", "which", "who", "whom", "whose",
    "why", "will", "with", "would", "you", "your",
];

pub fn is_stop_word(w: &str) -> bool {
    STOP_ASCII.binary_search(&w).is_ok()
}

pub fn tokenize_words(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '\'')
        .map(|w| {
            w.trim_matches('\'')
                .chars()
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|w| w.len() >= 2 && !is_stop_word(w))
        .collect()
}

#[inline]
fn dot_f64(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// Exact orthogonal Fast Walsh-Hadamard Transform (`H_512 / sqrt(512)`), `O(D log D)`.
pub fn fwht_inplace(buf: &mut [f64]) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    let mut h = 1usize;
    while h < n {
        let step = h << 1;
        let mut i = 0usize;
        while i < n {
            for j in i..(i + h) {
                let x = buf[j];
                let y = buf[j + h];
                buf[j] = x + y;
                buf[j + h] = x - y;
            }
            i += step;
        }
        h = step;
    }
    let inv = 1.0 / (n as f64).sqrt();
    for v in buf.iter_mut() {
        *v *= inv;
    }
}

#[inline]
fn add_signed_hash_d(v: &mut [f64], mask: usize, h: u64, w: f64) {
    let h1 = splitmix64(h);
    let idx1 = (h1 as usize) & mask;
    let s1 = if (h1 >> 63) == 0 { 1.0 } else { -1.0 };
    v[idx1] += s1 * w;

    let h2 = splitmix64(h1 ^ 0x517cc1b727220a95);
    let idx2 = (h2 as usize) & mask;
    let s2 = if (h2 >> 63) == 0 { 1.0 } else { -1.0 };
    v[idx2] += s2 * (w * (1.0 / 2.0_f64.sqrt()));
}

fn l2_normalize_inplace(v: &mut [f64]) -> bool {
    let n2: f64 = v.iter().map(|x| x * x).sum();
    if n2 > 1e-18 {
        let inv = 1.0 / n2.sqrt();
        for x in v.iter_mut() {
            *x *= inv;
        }
        true
    } else {
        false
    }
}

fn consonant_skeleton(word: &str) -> Option<String> {
    if word.len() < 5 || !word.is_ascii() {
        return None;
    }
    let mut out = String::with_capacity(word.len());
    for (i, ch) in word.chars().enumerate() {
        let is_vowel = matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u');
        if i == 0 || !is_vowel {
            out.push(ch);
        }
    }
    if out.len() >= 3 && out.len() < word.len() {
        Some(out)
    } else {
        None
    }
}

fn extract_salient_names_numbers(text: &str) -> Vec<String> {
    let mut out: Vec<_> = text
        .split(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '-' | '.'))
        .map(|name| name.trim_matches(['.', '-']))
        .filter(|name| {
            name.len() >= 2 && name.chars().any(|c| c.is_uppercase() || c.is_ascii_digit())
        })
        .map(str::to_lowercase)
        .collect();
    out.sort();
    out.dedup();
    out
}

// Sublinear-TF words and five-byte ASCII stems. The consonant skeleton also
// contributes to the character band, before that band is normalized.
fn add_words(
    words: &[String],
    idf_map: &BTreeMap<String, f64>,
    b_word: &mut [f64],
    b_char: &mut [f64],
) -> f64 {
    let mask = b_word.len() - 1;
    let has_idf = !idf_map.is_empty();
    let mut tf_map: BTreeMap<&str, u32> = BTreeMap::new();
    for w in words {
        *tf_map.entry(w.as_str()).or_insert(0) += 1;
    }
    let mut oov_count = 0usize;
    for (w, tf) in &tf_map {
        let in_vocab = !has_idf || idf_map.contains_key(*w);
        if !in_vocab {
            oov_count += 1;
        }
        let idf = idf_map.get(*w).copied().unwrap_or(4.2);
        let w_wt = (1.0 + f64::from(*tf).ln()) * idf.powf(1.12);
        // For unknown words, let the character band carry the match.
        let exact_mult = if in_vocab { 1.0 } else { 0.25 };
        let hw = fnv1a_64(w.as_bytes()) ^ 0x1010_0001;
        add_signed_hash_d(b_word, mask, hw, w_wt * exact_mult);

        // 5-char morphological stem prefix
        if w.is_ascii() && w.len() >= 6 {
            let stem = &w.as_bytes()[..5];
            let hs = fnv1a_64(stem) ^ 0x2020_0002;
            add_signed_hash_d(b_word, mask, hs, 0.42 * w_wt);
        }
        if let Some(skel) = consonant_skeleton(w) {
            let hk = fnv1a_64(skel.as_bytes()) ^ 0x3030_0003;
            add_signed_hash_d(b_char, mask, hk, 0.95 * idf.sqrt());
        }
    }

    oov_count as f64 / tf_map.len().max(1) as f64
}

fn add_bigrams(words: &[String], idf: &BTreeMap<String, f64>, band: &mut [f64]) {
    let mask = band.len() - 1;
    let mut key = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let weight = idf.get(word).copied().unwrap_or(3.5);
        // Keep an adjacent pair separate from a pair across a skipped word.
        for (gap, sep, salt, scale) in [(1, 0x1f, 0x4040_0004, 0.80), (2, 0x1e, 0x5050_0005, 0.35)]
        {
            if let Some(next) = words.get(i + gap) {
                let other = idf.get(next).copied().unwrap_or(3.5);
                key.clear();
                key.extend_from_slice(word.as_bytes());
                key.push(sep);
                key.extend_from_slice(next.as_bytes());
                let hash = fnv1a_64(&key) ^ salt;
                add_signed_hash_d(band, mask, hash, scale * (weight * other).sqrt());
            }
        }
    }
}

// Each window holds at most four Unicode scalar values of at most four bytes each.
fn gram_hash(gram: &[char]) -> u64 {
    let mut bytes = [0; 16];
    let mut n = 0;
    for c in gram {
        n += c.encode_utf8(&mut bytes[n..]).len();
    }
    fnv1a_64(&bytes[..n])
}

fn add_characters(text: &str, words: &[String], idf: &BTreeMap<String, f64>, band: &mut [f64]) {
    let mask = band.len() - 1;
    let mut seen = BTreeSet::new();
    for word in words {
        if !seen.insert(word) {
            continue;
        }
        let base = idf.get(word).copied().unwrap_or(4.2).powf(0.75);
        let mut padded = vec!['^'];
        padded.extend(word.chars());
        padded.push('$');
        for (win, scale) in [(3, 0.55), (4, 0.72)] {
            for gram in padded.windows(win) {
                let hash = gram_hash(gram) ^ (win as u64 * 0x6060_0006);
                add_signed_hash_d(band, mask, hash, scale * base);
            }
        }
    }
    // Include bigrams even where there are no word boundaries.
    let non_ascii: Vec<_> = text
        .chars()
        .filter(|c| !c.is_ascii() && !c.is_whitespace())
        .collect();
    for gram in non_ascii.windows(2) {
        add_signed_hash_d(band, mask, gram_hash(gram) ^ 0x7070_0007, 1.15);
    }
}

fn add_names(text: &str, idf: &BTreeMap<String, f64>, band: &mut [f64]) {
    let mask = band.len() - 1;
    for name in extract_salient_names_numbers(text) {
        if is_stop_word(&name) {
            continue;
        }
        let known = idf.is_empty() || idf.contains_key(&name);
        let weight = idf.get(&name).copied().unwrap_or(4.8);
        let hash = fnv1a_64(name.as_bytes()) ^ 0x8080_0008;
        add_signed_hash_d(band, mask, hash, if known { weight } else { 0.30 * weight });
        let chars: Vec<_> = name.chars().collect();
        for gram in chars.windows(3) {
            add_signed_hash_d(
                band,
                mask,
                gram_hash(gram) ^ 0x8888_0009,
                0.45 * weight.sqrt(),
            );
        }
    }
}

/// Mix four independently normalized bands with an orthogonal transform.
/// An empty IDF map uses fixed weights and treats all words as known.
pub fn encode_raw_spinor(text: &str, idf_map: &BTreeMap<String, f64>, dim: usize) -> Vec<f64> {
    let d = dimensions(dim);
    let mut b_word = vec![0.0; d];
    let mut b_bi = vec![0.0; d];
    let mut b_char = vec![0.0; d];
    let mut b_name = vec![0.0; d];
    let words = tokenize_words(text);
    let oov_frac = add_words(&words, idf_map, &mut b_word, &mut b_char);
    add_bigrams(&words, idf_map, &mut b_bi);
    add_characters(text, &words, idf_map, &mut b_char);
    add_names(text, idf_map, &mut b_name);

    let has_w = l2_normalize_inplace(&mut b_word);
    let has_bi = l2_normalize_inplace(&mut b_bi);
    let has_ch = l2_normalize_inplace(&mut b_char);
    let has_nm = l2_normalize_inplace(&mut b_name);

    let cw = if has_w {
        0.62 * (1.0 - 0.45 * oov_frac)
    } else {
        0.0
    };
    let cbi = if has_bi {
        0.24 * (1.0 - 0.50 * oov_frac)
    } else {
        0.0
    };
    let cch = if has_ch { 0.56 + 0.34 * oov_frac } else { 0.0 };
    let cnm = if has_nm { 0.32 } else { 0.0 };

    let mut out = vec![0.0_f64; d];
    for i in 0..d {
        out[i] = cw * b_word[i] + cbi * b_bi[i] + cch * b_char[i] + cnm * b_name[i];
    }

    fwht_inplace(&mut out);
    l2_normalize_inplace(&mut out);
    out
}

/// Cholesky decomposition `A = L L^T` for symmetric positive-definite `d x d` matrix stored row-major.
fn cholesky_decompose(a: &[f64], d: usize) -> Vec<f64> {
    let mut l = vec![0.0_f64; d * d];
    for i in 0..d {
        for j in 0..=i {
            let mut sum = a[i * d + j];
            let row_i = i * d;
            let row_j = j * d;
            for k in 0..j {
                sum -= l[row_i + k] * l[row_j + k];
            }
            if i == j {
                l[row_i + j] = sum.max(1e-12).sqrt();
            } else {
                l[row_i + j] = sum / l[row_j + j];
            }
        }
    }
    l
}

/// Solve `L L^T x = b` given lower-triangular Cholesky factor `L`.
fn cholesky_solve(l: &[f64], d: usize, b: &[f64]) -> Vec<f64> {
    let mut y = vec![0.0_f64; d];
    for i in 0..d {
        let mut sum = b[i];
        let row = i * d;
        for k in 0..i {
            sum -= l[row + k] * y[k];
        }
        y[i] = sum / l[row + i];
    }
    let mut x = vec![0.0_f64; d];
    for i in (0..d).rev() {
        let mut sum = y[i];
        for k in (i + 1)..d {
            sum -= l[k * d + i] * x[k];
        }
        x[i] = sum / l[i * d + i];
    }
    x
}

fn orthogonalize(v: &mut [f64], modes: &[(f64, Vec<f64>)]) {
    for (_, u) in modes {
        let dot = dot_f64(v, u);
        for (vi, &ui) in v.iter_mut().zip(u) {
            *vi -= dot * ui;
        }
    }
}

/// Deflated power iteration for top-`r` eigenpairs `(lambda, u)` of symmetric `d x d` covariance `C`.
fn top_eigenmodes(cov: &[f64], d: usize, r: usize) -> Vec<(f64, Vec<f64>)> {
    let mut modes: Vec<(f64, Vec<f64>)> = Vec::with_capacity(r);
    let mut c_work = cov.to_vec();
    for m in 0..r.min(d) {
        // Deterministic seed vector per mode
        let mut v = vec![0.0_f64; d];
        let mut s = splitmix64(0x91a2_b3c4_u64.wrapping_add((m as u64 + 1) * 0x9e37_79b9));
        for val in &mut v {
            s = splitmix64(s);
            *val = ((s as f64) / (u64::MAX as f64)) - 0.5;
        }
        orthogonalize(&mut v, &modes);
        let n0 = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if n0 <= 1e-12 {
            break;
        }
        for x in &mut v {
            *x /= n0;
        }
        let mut lam = 0.0;
        let mut w = vec![0.0_f64; d];
        for _ in 0..18 {
            for (wi, row) in w.iter_mut().zip(c_work.chunks_exact(d)) {
                *wi = dot_f64(row, &v);
            }
            orthogonalize(&mut w, &modes);
            lam = dot_f64(&w, &v);
            let nw = w.iter().map(|x| x * x).sum::<f64>().sqrt();
            if nw <= 1e-12 {
                break;
            }
            for i in 0..d {
                v[i] = w[i] / nw;
            }
        }
        if lam <= 1e-10 {
            break;
        }
        // Exact Hotelling deflation: C <- C - lam * v v^T
        for i in 0..d {
            let lv = lam * v[i];
            let row = &mut c_work[i * d..(i + 1) * d];
            for j in 0..d {
                row[j] -= lv * v[j];
            }
        }
        modes.push((lam, v));
    }
    modes
}

#[derive(Debug, Clone)]
pub struct EmbedQueryOutput {
    pub whitened: Vec<f64>,
    pub raw: Vec<f64>,
    /// Calibrated in-cone / OOD support gauge (`[0, 1]`): high when query aligns cleanly with
    /// whitened signal geometry, low when query is OOD / pure background noise.
    pub h_pgate_norm: f64,
    /// Whitened-to-raw norm preservation ratio (`||W_zca(q)|| / ||q||`).
    pub bg_suppress_ratio: f64,
}

/// A single corpus with Soft-ZCA whitening and two Cholesky ridge systems.
pub struct PhysicsEmbedder {
    pub scope_id: i64,
    pub dim: usize,
    pub bg_rank: usize,
    pub tau_bg: f64,
    pub ridge_lam_sharp: f64,
    pub ridge_lam_smooth: f64,
    pub active: Vec<bool>,
    pub n_active: usize,
    /// Raw spinors, retained for rank-one downdates until the document is erased.
    pub raw_vecs: Vec<Vec<f64>>,
    /// Whitened hyperspherical vectors `z_i = W_zca(x_i) / ||W_zca(x_i)|| in S^{D-1}`
    pub whitened_vecs: Vec<Vec<f64>>,
    /// Exact FP64 running sufficient statistics (`sum_i x_i`, `sum_i x_i x_i^T`)
    sum_x: Vec<f64>,
    scatter: Vec<f64>,
    /// Derived whitening parameters
    mean_x: Vec<f64>,
    pub bg_modes: Vec<(f64, Vec<f64>)>,
    /// Coordinates in decreasing order of whitened energy.
    pub mrl_order: Vec<usize>,
    /// Exact Cholesky factors for Dual-Lambda Ridge `(S_centered + lam * I) = L L^T`
    chol_sharp: Vec<f64>,
    chol_smooth: Vec<f64>,
}

impl PhysicsEmbedder {
    pub fn build(
        scope_id: i64,
        texts: &[String],
        idf_map: &BTreeMap<String, f64>,
        dim: usize,
        bg_rank: usize,
    ) -> Self {
        Self::from_texts(
            scope_id,
            texts.iter().map(String::as_str),
            idf_map,
            dim,
            bg_rank,
        )
    }

    fn from_texts<'a>(
        scope_id: i64,
        texts: impl ExactSizeIterator<Item = &'a str>,
        idf_map: &BTreeMap<String, f64>,
        dim: usize,
        bg_rank: usize,
    ) -> Self {
        let d = dimensions(dim);
        let n = texts.len();
        let mut raw_vecs = Vec::with_capacity(n);
        let mut sum_x = vec![0.0_f64; d];
        let mut scatter = vec![0.0_f64; d * d];

        for t in texts {
            let x = encode_raw_spinor(t, idf_map, d);
            for i in 0..d {
                let xi = x[i];
                sum_x[i] += xi;
                let row = &mut scatter[i * d..(i + 1) * d];
                for j in i..d {
                    row[j] += xi * x[j];
                }
            }
            raw_vecs.push(x);
        }
        // Symmetrize lower triangle
        for i in 0..d {
            for j in 0..i {
                scatter[i * d + j] = scatter[j * d + i];
            }
        }

        let mut emb = Self {
            scope_id,
            dim: d,
            bg_rank: bg_rank.min(d / 4),
            tau_bg: 0.035,
            ridge_lam_sharp: 0.0,
            ridge_lam_smooth: 0.0,
            active: vec![true; n],
            n_active: n,
            raw_vecs,
            whitened_vecs: vec![Vec::new(); n],
            sum_x,
            scatter,
            mean_x: vec![0.0; d],
            bg_modes: Vec::new(),
            mrl_order: (0..d).collect(),
            chol_sharp: Vec::new(),
            chol_smooth: Vec::new(),
        };
        emb.refresh_operators();
        emb
    }

    /// Recomputes exact `soft_zca_bg` whitening eigenmodes, Matryoshka ordering, whitened doc vectors,
    /// and exact Dual-Lambda Cholesky Ridge factors from exact sufficient statistics `(sum_x, scatter)`.
    pub fn refresh_operators(&mut self) {
        let d = self.dim;
        let nf = self.n_active.max(1) as f64;
        self.ridge_lam_sharp = (0.045 * nf.sqrt()).clamp(0.45, 5.5);
        self.ridge_lam_smooth = (0.25 * nf.sqrt()).clamp(2.5, 32.0);
        for i in 0..d {
            self.mean_x[i] = self.sum_x[i] / nf;
        }
        // Exact centered covariance C = S / N - mu mu^T
        let mut cov = vec![0.0_f64; d * d];
        for i in 0..d {
            let mi = self.mean_x[i];
            let s_row = &self.scatter[i * d..(i + 1) * d];
            let c_row = &mut cov[i * d..(i + 1) * d];
            for j in 0..d {
                c_row[j] = (s_row[j] / nf) - mi * self.mean_x[j];
            }
        }
        // Limit the background rank in small corpora.
        let eff_rank = self.bg_rank.min(self.n_active / 8);
        self.bg_modes = if eff_rank > 0 {
            top_eigenmodes(&cov, d, eff_rank)
        } else {
            Vec::new()
        };

        self.refresh_vectors();
        self.refresh_ridge(nf);
    }

    fn refresh_vectors(&mut self) {
        let d = self.dim;
        let mut coord_var = vec![0.0_f64; d];
        for i in 0..self.raw_vecs.len() {
            if !self.active[i] {
                continue;
            }
            let (w, _) = self.apply_soft_zca(&self.raw_vecs[i]);
            for (c, &val) in w.iter().enumerate() {
                coord_var[c] += val * val;
            }
            self.whitened_vecs[i] = w;
        }
        // Matryoshka coordinate ordering (highest whitened signal energy first)
        let mut ord: Vec<usize> = (0..d).collect();
        ord.sort_unstable_by(|&a, &b| {
            coord_var[b]
                .total_cmp(&coord_var[a])
                .then_with(|| a.cmp(&b))
        });
        self.mrl_order = ord;
    }

    fn centering(&self) -> f64 {
        if self.n_active >= 20 { 0.35 } else { 0.0 }
    }

    // Dual-Lambda Ridge systems: A_lam = (S - alpha_c * N * mu mu^T) + lam * I.
    fn refresh_ridge(&mut self, nf: f64) {
        let d = self.dim;
        let alpha_c = self.centering();
        let mut a_sharp = vec![0.0_f64; d * d];
        let mut a_smooth = vec![0.0_f64; d * d];
        for i in 0..d {
            let mi = self.mean_x[i];
            let s_row = &self.scatter[i * d..(i + 1) * d];
            for j in 0..d {
                let base = s_row[j] - alpha_c * nf * mi * self.mean_x[j];
                a_sharp[i * d + j] = base + if i == j { self.ridge_lam_sharp } else { 0.0 };
                a_smooth[i * d + j] = base + if i == j { self.ridge_lam_smooth } else { 0.0 };
            }
        }
        self.chol_sharp = cholesky_decompose(&a_sharp, d);
        self.chol_smooth = cholesky_decompose(&a_smooth, d);
    }

    /// Exact rank-1 unlearning (`erase_exact`): removes `doc_idx` from `sum_x` and `scatter`,
    /// then refreshes whitening and both ridge factors. Document indices stay stable.
    pub fn erase_exact(&mut self, doc_idx: usize) -> bool {
        if doc_idx >= self.active.len() || !self.active[doc_idx] {
            return false;
        }
        self.active[doc_idx] = false;
        self.n_active -= 1;
        let d = self.dim;
        let x = std::mem::take(&mut self.raw_vecs[doc_idx]);
        for i in 0..d {
            let xi = x[i];
            self.sum_x[i] -= xi;
            let row = &mut self.scatter[i * d..(i + 1) * d];
            for j in 0..d {
                row[j] -= xi * x[j];
            }
        }
        self.whitened_vecs[doc_idx] = Vec::new();
        self.refresh_operators();
        true
    }

    /// Applies per-scope `soft_zca_bg` whitening `(C + tau I)^{-1/2}` onto `S^{D-1}`.
    /// Returns `(whitened_unit_vec, bg_suppress_ratio)`.
    fn apply_soft_zca(&self, raw: &[f64]) -> (Vec<f64>, f64) {
        let d = self.dim;
        let alpha_mu = self.centering();
        let mut v = vec![0.0_f64; d];
        for i in 0..d {
            v[i] = raw[i] - alpha_mu * self.mean_x[i];
        }
        let pre_norm = v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
        let eff_tau = self.tau_bg.max(2.5 / (self.n_active.max(1) as f64));
        for (lam, u) in &self.bg_modes {
            let gain = (1.0 - 1.0 / (1.0 + (*lam / eff_tau).max(0.0)).sqrt()).min(0.72);
            let proj = dot_f64(&v, u);
            let coeff = gain * proj;
            for (vi, &ui) in v.iter_mut().zip(u.iter()) {
                *vi -= coeff * ui;
            }
        }
        let post_norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        let ratio = (post_norm / pre_norm).clamp(0.0, 1.0);
        if post_norm > 1e-12 {
            for x in &mut v {
                *x /= post_norm;
            }
        }
        (v, ratio)
    }

    /// Apply the corpus projection to a raw spinor of this dimension.
    pub fn whiten_raw_vector(&self, raw: &[f64]) -> Vec<f64> {
        self.apply_soft_zca(raw).0
    }

    /// Embeds a query and produces both its whitened vector and calibrated `h_pgate_norm` OOD gauge.
    pub fn embed_query(&self, question: &str, idf_map: &BTreeMap<String, f64>) -> EmbedQueryOutput {
        let raw = encode_raw_spinor(question, idf_map, self.dim);
        let (whitened, bg_ratio) = self.apply_soft_zca(&raw);
        // Quick in-cone signal energy estimate: raw norm after background subtraction
        let h_pgate_norm = bg_ratio.clamp(0.0, 1.0);
        EmbedQueryOutput {
            whitened,
            raw,
            h_pgate_norm,
            bg_suppress_ratio: bg_ratio,
        }
    }

    /// Unit projection onto the leading coordinates by whitened variance.
    pub fn mrl_prefix(&self, whitened: &[f64], fast_dims: usize) -> Vec<f64> {
        let k = fast_dims.min(self.dim);
        let mut out: Vec<f64> = self.mrl_order[..k]
            .iter()
            .map(|&idx| whitened[idx])
            .collect();
        let norm = out.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm > 1e-12 {
            for x in &mut out {
                *x /= norm;
            }
        }
        out
    }

    /// Full vector in the same order as `mrl_prefix`, for a Store MRL funnel.
    pub fn mrl_ordered_f32(&self, whitened: &[f64]) -> Vec<f32> {
        unit_f32(self.mrl_order.iter().map(|&i| whitened[i]))
    }

    /// Whitened cosine scores and support calibrated against the full positive pool.
    pub fn search_phys_embed(
        &self,
        question: &str,
        idf_map: &BTreeMap<String, f64>,
        rows: usize,
    ) -> (Vec<(usize, f32)>, f64) {
        let q = self.embed_query(question, idf_map);
        let mut scores: Vec<(usize, f64)> = Vec::with_capacity(self.n_active);
        for (i, dv) in self.whitened_vecs.iter().enumerate() {
            if !self.active[i] || dv.is_empty() {
                continue;
            }
            let dot = dot_f64(&q.whitened, dv);
            if dot > 0.0 {
                scores.push((i, dot));
            }
        }
        scores.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        // Calibrate with peak cone height and the peak-to-bulk margin.
        let h_pgate = if scores.len() >= 10 {
            let top1 = scores[0].1;
            let bulk = scores[5..10].iter().map(|x| x.1).sum::<f64>() / 5.0;
            let margin = (top1 - bulk).max(0.0);
            ((top1 * 1.4 + margin * 2.2) * q.bg_suppress_ratio).clamp(0.0, 1.0)
        } else if let Some(&(_, top1)) = scores.first() {
            (top1 * q.bg_suppress_ratio).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Break ties at the precision returned to the caller, before cutting.
        for tied in scores.chunk_by_mut(|a, b| a.1 as f32 == b.1 as f32) {
            tied.sort_unstable_by_key(|p| p.0);
        }
        scores.truncate(rows);
        let out = scores.into_iter().map(|(k, s)| (k, s as f32)).collect();
        (out, h_pgate)
    }

    /// Slater-Pauli selection penalizes similarity to already chosen documents.
    pub fn search_phys_embed_slater(
        &self,
        question: &str,
        idf_map: &BTreeMap<String, f64>,
        rows: usize,
        pauli_lam: f64,
    ) -> Vec<(usize, f32)> {
        let pool_k = rows.saturating_mul(3).min(180).max(rows);
        let (mut pool, _) = self.search_phys_embed(question, idf_map, pool_k);
        if pool.len() < 2 || (pool.len() == 2 && pool[0].1 > pool[1].1) {
            pool.truncate(rows);
            return pool;
        }
        let m = pool.len();
        let mut used = vec![false; m];
        let mut max_sim_to_chosen = vec![0.0_f64; m];
        let mut chosen_ids: Vec<usize> = Vec::with_capacity(rows.min(m));
        let mut chosen_raw: Vec<f64> = Vec::with_capacity(rows.min(m));

        for step in 0..rows.min(m) {
            let mut best_i = usize::MAX;
            let mut best_val = f64::NEG_INFINITY;
            for i in 0..m {
                if used[i] {
                    continue;
                }
                let base = f64::from(pool[i].1);
                let penalty = if step == 0 {
                    0.0
                } else {
                    pauli_lam * max_sim_to_chosen[i] * max_sim_to_chosen[i]
                };
                let eff = base - penalty;
                if eff > best_val
                    || (eff == best_val && best_i != usize::MAX && pool[i].0 < pool[best_i].0)
                {
                    best_val = eff;
                    best_i = i;
                }
            }
            if best_i == usize::MAX {
                break;
            }
            used[best_i] = true;
            let doc_id = pool[best_i].0;
            chosen_ids.push(doc_id);
            chosen_raw.push(best_val);
            let vc = &self.whitened_vecs[doc_id];
            for j in 0..m {
                if !used[j] {
                    let sim = dot_f64(vc, &self.whitened_vecs[pool[j].0]).max(0.0);
                    if sim > max_sim_to_chosen[j] {
                        max_sim_to_chosen[j] = sim;
                    }
                }
            }
        }

        // Carry a margin backwards so sorting by score preserves selection order,
        // including ties and heavily penalized, redundant candidates at the tail.
        let mut next = 0.0_f64;
        for (pos, score) in chosen_raw.iter_mut().enumerate().rev() {
            let value = 10.0 * (-0.042 * (pos as f64)).exp() + 0.35 * *score;
            *score = value.max(next + 1e-4);
            next = *score;
        }
        chosen_ids
            .into_iter()
            .zip(chosen_raw)
            .map(|(id, sc)| (id, sc as f32))
            .collect()
    }

    /// Solve both centered ridge systems and score against the blended direction.
    pub fn search_phys_ridge(
        &self,
        question: &str,
        idf_map: &BTreeMap<String, f64>,
        rows: usize,
    ) -> Vec<(usize, f32)> {
        let raw_q = encode_raw_spinor(question, idf_map, self.dim);
        let alpha_c = self.centering();
        let q_c: Vec<f64> = (0..self.dim)
            .map(|i| raw_q[i] - alpha_c * self.mean_x[i])
            .collect();
        let w_sharp = cholesky_solve(&self.chol_sharp, self.dim, &q_c);
        let w_smooth = cholesky_solve(&self.chol_smooth, self.dim, &q_c);
        let n_sh = w_sharp.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
        let n_sm = w_smooth
            .iter()
            .map(|x| x * x)
            .sum::<f64>()
            .sqrt()
            .max(1e-12);
        let w_comb: Vec<f64> = (0..self.dim)
            .map(|i| 0.65 * (w_sharp[i] / n_sh) + 0.35 * (w_smooth[i] / n_sm))
            .collect();
        let mu_dot = dot_f64(&self.mean_x, &w_comb);

        let mut scores: Vec<(usize, f32)> = Vec::with_capacity(self.n_active);
        for (i, xv) in self.raw_vecs.iter().enumerate() {
            if !self.active[i] {
                continue;
            }
            let s = dot_f64(xv, &w_comb) - alpha_c * mu_dot;
            if s > 0.0 {
                scores.push((i, s as f32));
            }
        }
        scores.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        scores.truncate(rows);
        scores
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopePartitionKey {
    pub place: Place,
    pub level: u8,
    pub unheld_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhysicsRowMeta {
    pub key: RowKey,
    pub place: Place,
    pub level: u8,
    pub held: bool,
    pub readers: BTreeSet<Id>,
    pub writer_class: u8,
    pub written_at: Moment,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhysicsViewerSight {
    pub place: Place,
    pub max_level: u8,
    pub reader_id: Id,
    pub allowed_writer_mask: u64,
    pub since: Option<Moment>,
    pub until: Option<Moment>,
}

impl PhysicsRowMeta {
    // No key for a restricted row: it can only enter the held overlay.
    fn shared_key(&self) -> Option<ScopePartitionKey> {
        (!self.held && self.readers.is_empty()).then_some(ScopePartitionKey {
            place: self.place,
            level: self.level,
            unheld_only: true,
        })
    }
}

impl PhysicsViewerSight {
    pub fn can_see(&self, row: &PhysicsRowMeta) -> bool {
        row.place == self.place
            && row.level <= self.max_level
            && ((self.allowed_writer_mask >> (row.writer_class & 63)) & 1) != 0
            && self.since.is_none_or(|s| row.written_at >= s)
            && self.until.is_none_or(|u| row.written_at <= u)
            && (row.shared_key().is_some() || row.readers.contains(&self.reader_id))
    }
}

struct SharedPartition {
    // Slots stay in RowKey order. Erasure drops the text without renumbering survivors.
    rows: Vec<Option<PhysicsRowMeta>>,
    model: PhysicsEmbedder,
}

impl SharedPartition {
    // Place and level were checked by the caller. An FP64 downdate can leave
    // roundoff. A time- or writer-restricted reader must not see even that
    // trace of a possibly excluded row, so a vacant slot also forces a local fit.
    fn reusable_by(&self, viewer: &PhysicsViewerSight) -> bool {
        (viewer.since.is_none() && viewer.until.is_none() && viewer.allowed_writer_mask == u64::MAX)
            || self
                .rows
                .iter()
                .all(|slot| slot.as_ref().is_some_and(|row| viewer.can_see(row)))
    }
}

/// Per-place, per-level models. Held rows have neither a shared vector nor a shared slot.
pub struct PartitionedPhysicsIndex {
    dim: usize,
    bg_rank: usize,
    partitions: BTreeMap<ScopePartitionKey, SharedPartition>,
    slots: BTreeMap<RowKey, (ScopePartitionKey, usize)>,
    held_rows: BTreeMap<RowKey, PhysicsRowMeta>,
}

// Keep the reference encoder's fixed weights here. A corpus-dependent IDF would
// change surviving raw vectors on erase, invalidating a rank-one downdate.
// Only whitening, MRL order and ridge adapt to the admitted corpus.
const RAW_IDF: BTreeMap<String, f64> = BTreeMap::new();

impl PartitionedPhysicsIndex {
    pub fn build(rows: &[PhysicsRowMeta], dim: usize, bg_rank: usize) -> Self {
        let mut index = Self {
            dim: dimensions(dim),
            bg_rank,
            partitions: BTreeMap::new(),
            slots: BTreeMap::new(),
            held_rows: BTreeMap::new(),
        };
        // Match successive upserts, but fit each partition just once.
        let latest: BTreeMap<_, _> = rows.iter().map(|row| (&row.key, row)).collect();
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for row in latest.into_values() {
            if let Some(key) = row.shared_key() {
                groups.entry(key).or_default().push(row.clone());
            } else {
                index.held_rows.insert(row.key.clone(), row.clone());
            }
        }
        for (key, group) in groups {
            index.install(key, group);
        }
        index
    }

    fn fit<'a>(&self, rows: impl ExactSizeIterator<Item = &'a PhysicsRowMeta>) -> PhysicsEmbedder {
        PhysicsEmbedder::from_texts(
            0,
            rows.map(|r| r.text.as_str()),
            &RAW_IDF,
            self.dim,
            self.bg_rank,
        )
    }

    fn install(&mut self, key: ScopePartitionKey, rows: Vec<PhysicsRowMeta>) {
        let model = self.fit(rows.iter());
        for (i, row) in rows.iter().enumerate() {
            self.slots.insert(row.key.clone(), (key, i));
        }
        let rows = rows.into_iter().map(Some).collect();
        self.partitions.insert(key, SharedPartition { rows, model });
    }

    pub fn upsert_row(&mut self, row: PhysicsRowMeta) {
        self.erase_exact_row(&row.key);
        let Some(key) = row.shared_key() else {
            self.held_rows.insert(row.key.clone(), row);
            return;
        };
        let mut rows: Vec<_> = self
            .partitions
            .remove(&key)
            .into_iter()
            .flat_map(|partition| partition.rows)
            .flatten()
            .collect();
        let at = rows.partition_point(|existing| existing.key < row.key);
        rows.insert(at, row);
        self.install(key, rows);
    }

    pub fn erase_exact_row(&mut self, key: &RowKey) -> bool {
        if self.held_rows.remove(key).is_some() {
            return true;
        }
        let Some((scope, i)) = self.slots.remove(key) else {
            return false;
        };
        let partition = self
            .partitions
            .get_mut(&scope)
            .expect("a slot belongs to a partition");
        partition.rows[i] = None;
        partition.model.erase_exact(i);
        if partition.model.n_active == 0 {
            self.partitions.remove(&scope);
        }
        true
    }

    pub fn erase_exact_rows(&mut self, keys: &[RowKey]) -> usize {
        keys.iter().filter(|key| self.erase_exact_row(key)).count()
    }

    pub fn search_phys_embed(
        &self,
        viewer: &PhysicsViewerSight,
        question: &str,
        top_k: usize,
    ) -> (Vec<(RowKey, f32)>, f64) {
        self.rank(viewer, top_k, |model| {
            model.search_phys_embed(question, &RAW_IDF, top_k)
        })
    }

    pub fn search_phys_embed_slater(
        &self,
        viewer: &PhysicsViewerSight,
        question: &str,
        top_k: usize,
        pauli_lam: f64,
    ) -> Vec<(RowKey, f32)> {
        self.rank(viewer, top_k, |model| {
            (
                model.search_phys_embed_slater(question, &RAW_IDF, top_k, pauli_lam),
                0.0,
            )
        })
        .0
    }

    pub fn search_phys_ridge(
        &self,
        viewer: &PhysicsViewerSight,
        question: &str,
        top_k: usize,
    ) -> Vec<(RowKey, f32)> {
        self.rank(viewer, top_k, |model| {
            (model.search_phys_ridge(question, &RAW_IDF, top_k), 0.0)
        })
        .0
    }

    // Each scorer sees one admitted corpus at a time. Keep its scores intact
    // and report the strongest calibrated support among the visible corpora.
    fn rank(
        &self,
        viewer: &PhysicsViewerSight,
        top_k: usize,
        score: impl Fn(&PhysicsEmbedder) -> (Vec<(usize, f32)>, f64),
    ) -> (Vec<(RowKey, f32)>, f64) {
        let mut result = Ranking::default();
        let local = |result: &mut Ranking, rows: Vec<&PhysicsRowMeta>| {
            if !rows.is_empty() {
                let model = self.fit(rows.iter().copied());
                result.add(score(&model), |i| &rows[i].key);
            }
        };
        for (key, partition) in &self.partitions {
            if key.place != viewer.place || key.level > viewer.max_level {
                continue;
            }
            if partition.reusable_by(viewer) {
                result.add(score(&partition.model), |i| {
                    &partition.rows[i].as_ref().expect("active document").key
                });
            } else {
                let rows = partition
                    .rows
                    .iter()
                    .flatten()
                    .filter(|r| viewer.can_see(r));
                local(&mut result, rows.collect());
            }
        }
        let held = self.held_rows.values().filter(|r| viewer.can_see(r));
        local(&mut result, held.collect());
        result
            .hits
            .sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        result.hits.truncate(top_k);
        (result.hits, result.support)
    }
}

#[derive(Default)]
struct Ranking {
    hits: Vec<(RowKey, f32)>,
    support: f64,
}

impl Ranking {
    fn add<'a>(
        &mut self,
        (hits, support): (Vec<(usize, f32)>, f64),
        key: impl Fn(usize) -> &'a RowKey,
    ) {
        self.hits
            .extend(hits.into_iter().map(|(i, score)| (key(i).clone(), score)));
        self.support = self.support.max(support);
    }
}
