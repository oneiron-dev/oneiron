//! Pure-Rust tokenizer and localized spatial wave-packet splitter matching `oneiron_phys_v6.py`.

use std::collections::BTreeSet;

/// Sorted static list of the exact 113 stopwords from `oneiron_phys_v6.py` lines 32-44.
pub const STOPWORDS: &[&str] = &[
    "a", "about", "above", "after", "again", "all", "also", "an", "and", "any", "are", "at", "be",
    "been", "before", "being", "below", "between", "both", "but", "by", "can", "could", "did",
    "do", "does", "during", "each", "else", "few", "for", "from", "had", "has", "have", "he",
    "her", "here", "him", "his", "how", "i", "if", "in", "into", "is", "it", "its", "just", "know",
    "like", "may", "me", "might", "more", "most", "must", "my", "no", "nor", "not", "of", "off",
    "on", "once", "only", "or", "other", "our", "out", "over", "own", "please", "really", "same",
    "shall", "she", "should", "so", "some", "such", "than", "that", "the", "their", "them", "then",
    "there", "these", "they", "think", "this", "those", "through", "to", "too", "under", "very",
    "was", "we", "were", "what", "when", "where", "which", "who", "whom", "why", "will", "with",
    "would", "you", "your",
];

#[inline]
pub fn is_stopword(tok: &str) -> bool {
    STOPWORDS.binary_search(&tok).is_ok()
}

// Preserve ASCII behavior. In unsegmented kana/Han/Hangul runs use
// overlapping scalar pairs (a single character is its own token).
fn paired(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xac00..=0xd7af | 0xff66..=0xff9f)
}

pub(crate) fn visit_tokens(lower: &str, mut emit: impl FnMut(&str)) {
    let mut input = lower.char_indices().peekable();
    while let Some((start, c)) = input.next() {
        if paired(c) {
            let mut left = start;
            while let Some(&(i, ch)) = input.peek() {
                if !paired(ch) {
                    break;
                }
                emit(&lower[left..i + ch.len_utf8()]);
                left = i;
                input.next();
            }
            if left == start {
                emit(&lower[start..start + c.len_utf8()]);
            }
        } else if c.is_alphanumeric() || c == '_' || c == '\'' {
            let mut end = start + c.len_utf8();
            while let Some(&(i, ch)) = input.peek() {
                if paired(ch) || !(ch.is_alphanumeric() || ch == '_' || ch == '\'') {
                    break;
                }
                end = i + ch.len_utf8();
                input.next();
            }
            let w = &lower[start..end];
            if end > start + c.len_utf8() && !is_stopword(w) {
                emit(w);
            }
        }
    }
}

pub fn tokenize_clean(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower: String = text.chars().flat_map(char::to_lowercase).collect();
    visit_tokens(&lower, |s| out.push(s.to_owned()));
    out
}

/// Exact match for Python's `list(dict.fromkeys(tokenize_clean(text)))` (unique, preserving first-seen order).
pub fn tokenize_unique_ordered(text: &str) -> Vec<String> {
    let toks = tokenize_clean(text);
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(toks.len());
    for t in toks {
        if seen.insert(t.clone()) {
            out.push(t);
        }
    }
    out
}

/// Split a turn's token stream into overlapping localized spatial wave-packets (length <= `patch_len`).
/// Matches `oneiron_phys_v6.py:65-80`.
pub fn split_wave_packets(toks: &[String], patch_len: usize, stride: usize) -> Vec<Vec<String>> {
    assert!(stride > 0 && patch_len > 0, "invalid packet window");
    let n = toks.len();
    if n <= patch_len {
        return vec![toks.to_vec()];
    }
    let mut patches = Vec::new();
    let mut start = 0usize;
    while start < n {
        let end = n.min(start.saturating_add(patch_len));
        if end > start {
            patches.push(toks[start..end].to_vec());
        }
        if end >= n {
            break;
        }
        start = start.saturating_add(stride);
    }
    patches
}
#[inline]
fn quat_mul_inplace(acc: &mut [f64], u: &[f64]) {
    debug_assert_eq!(acc.len(), u.len());
    debug_assert_eq!(acc.len() % 4, 0);
    quat_mul_scalar(acc, u);
}

fn quat_mul_scalar(acc: &mut [f64], u: &[f64]) {
    let mut i = 0;
    let n = acc.len();
    while i < n {
        let a0 = acc[i];
        let a1 = acc[i + 1];
        let a2 = acc[i + 2];
        let a3 = acc[i + 3];
        let b0 = u[i];
        let b1 = u[i + 1];
        let b2 = u[i + 2];
        let b3 = u[i + 3];
        acc[i] = a0 * b0 - a1 * b1 - a2 * b2 - a3 * b3;
        acc[i + 1] = a0 * b1 + a1 * b0 + a2 * b3 - a3 * b2;
        acc[i + 2] = a0 * b2 - a1 * b3 + a2 * b0 + a3 * b1;
        acc[i + 3] = a0 * b3 + a1 * b2 - a2 * b1 + a3 * b0;
        i += 4;
    }
}

#[derive(Clone)]
pub struct SU2TriBandTransducerV6 {
    pub k_channels: usize,
    pub dim: usize,
    pub bd_decay: f64,
    pub bd_max_trim: usize,
    pub bd_min_prefix: usize,
    /// Flat row-major `(256, k_channels, 4)` table of unit `SU(2)` quaternions (`length = 256 * dim`).
    pub u_tab: Vec<f64>,
}

impl SU2TriBandTransducerV6 {
    /// Construct a deterministic standalone transducer using pure-Rust SplitMix64 + Box-Muller
    /// unit-quaternion generators on `SU(2)^K`.
    pub fn new(k_channels: usize, seed: u64) -> Self {
        Self::with_params(k_channels, seed, 0.60, 3, 5)
    }

    pub fn with_params(
        k_channels: usize,
        seed: u64,
        bd_decay: f64,
        bd_max_trim: usize,
        bd_min_prefix: usize,
    ) -> Self {
        assert!(k_channels > 0, "k_channels must be > 0");
        let dim = 4 * k_channels;
        let mut rng = SplitMix64(seed);
        let mut u_tab = vec![0.0f64; 256 * dim];
        for b in 0..256 {
            let base = b * dim;
            for c in 0..k_channels {
                let off = base + 4 * c;
                let (q0, q1) = rng.next_normal_pair();
                let (q2, q3) = rng.next_normal_pair();
                let nrm = (q0 * q0 + q1 * q1 + q2 * q2 + q3 * q3).sqrt().max(1e-12);
                u_tab[off] = q0 / nrm;
                u_tab[off + 1] = q1 / nrm;
                u_tab[off + 2] = q2 / nrm;
                u_tab[off + 3] = q3 / nrm;
            }
        }
        Self {
            k_channels,
            dim,
            bd_decay,
            bd_max_trim,
            bd_min_prefix,
            u_tab,
        }
    }
    /// Compute normalized `SU(2)^K` Wilson path into caller-provided scratch buffer `acc` (`len == dim`).
    #[inline]
    pub fn wilson_path_into(&self, byte_seq: &[u8], acc: &mut [f64]) {
        debug_assert_eq!(acc.len(), self.dim);
        acc.fill(0.0);
        for c in 0..self.k_channels {
            acc[4 * c] = 1.0;
        }
        let dim = self.dim;
        for &b in byte_seq {
            let off = (b as usize) * dim;
            quat_mul_inplace(acc, &self.u_tab[off..off + dim]);
        }
        let nrm = norm_f64(acc).max(1e-12);
        let inv = 1.0 / nrm;
        for v in acc.iter_mut() {
            *v *= inv;
        }
    }
    pub(crate) fn uncached_into(
        &self,
        word: &str,
        core: &mut [f64],
        bd: &mut [f64],
        morph: &mut [f64],
        tmp: &mut [f64],
    ) {
        let bytes = word.as_bytes();
        self.wilson_path_into(bytes, core);
        let (path, tri) = tmp.split_at_mut(self.dim);
        if self.bd_decay <= 1e-12 || bytes.len() <= self.bd_min_prefix {
            bd.copy_from_slice(core);
        } else {
            bd.fill(0.0);
            path.fill(0.0);
            for c in path.chunks_exact_mut(4) {
                c[0] = 1.0;
            }
            let keep = self
                .bd_min_prefix
                .max(bytes.len().saturating_sub(self.bd_max_trim));
            for (i, &b) in bytes.iter().enumerate() {
                let off = b as usize * self.dim;
                quat_mul_inplace(path, &self.u_tab[off..off + self.dim]);
                if i + 1 >= keep {
                    let scale = self.bd_decay.powi((bytes.len() - i - 1) as i32)
                        / norm_f64(path).max(1e-12);
                    axpy_f64(bd, path, scale);
                }
            }
            let inv = 1.0 / norm_f64(bd).max(1e-12);
            for x in bd {
                *x *= inv;
            }
        }
        if bytes.len() <= 1 {
            morph.copy_from_slice(core);
            return;
        }
        let at = |i: usize| {
            if i == 0 {
                1
            } else {
                bytes.get(i - 1).copied().unwrap_or(2)
            }
        };
        for (dst, width, tag) in [(&mut *morph, 2usize, 128usize), (&mut *tri, 3, 192)] {
            dst.fill(0.0);
            for i in 0..bytes.len() + 3 - width {
                let seq = [(tag + i.min(31)) as u8, at(i), at(i + 1), at(i + 2)];
                self.wilson_path_into(&seq[..=width], path);
                for (d, p) in dst.iter_mut().zip(path.iter()) {
                    *d += *p;
                }
            }
            let n = norm_f64(dst);
            if n > 1e-12 {
                let inv = 1.0 / n;
                for x in dst {
                    *x *= inv;
                }
            }
        }
        for (m, t) in morph.iter_mut().zip(tri.iter()) {
            *m = 0.52 * *m + 0.48 * *t;
        }
        let inv = 1.0 / norm_f64(morph).max(1e-12);
        for x in morph {
            *x *= inv;
        }
    }
}

use crate::math::{axpy_f64, norm_f64, splitmix64};
struct SplitMix64(u64);
impl SplitMix64 {
    fn uniform(&mut self) -> f64 {
        let x = splitmix64(self.0);
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        ((x >> 11) as f64 + 1.) / (1_u64 << 53) as f64
    }
    fn next_normal_pair(&mut self) -> (f64, f64) {
        let radius = (-2.0 * self.uniform().ln()).sqrt();
        let (s, c) = (std::f64::consts::TAU * self.uniform()).sin_cos();
        (radius * c, radius * s)
    }
}
