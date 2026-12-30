//! Internal semantic layer: signed lexical bands, FWHT and soft ZCA.
use crate::corpus::{Check, Work};
use crate::terms::{is_stop_word, tokenize_words};
use std::collections::{BTreeMap, BTreeSet};

pub const FWHT_DIM: usize = 512;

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
fn fwht_inplace(buf: &mut [f64]) {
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
    v[idx2] += s2 * (w * 0.7071067811865475);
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
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut salient = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            if ch.is_uppercase() || ch.is_ascii_digit() {
                salient = true;
            }
            cur.push(ch);
        } else {
            let t = cur.trim_matches(|c: char| c == '.' || c == '-');
            if salient && t.len() >= 2 {
                out.push(t.to_lowercase());
            }
            cur.clear();
            salient = false;
        }
    }
    let t = cur.trim_matches(|c: char| c == '.' || c == '-');
    if salient && t.len() >= 2 {
        out.push(t.to_lowercase());
    }
    out.sort();
    out.dedup();
    out
}

/// 4-band spinor / exact power-of-2 FWHT raw embedding of arbitrary text into `S^{d - 1}`.
/// Each physical band is independently L2-normalized before coupling so no band swamps another,
/// and OOV/typo tokens redirect energy cleanly into character n-grams + stem + consonant skeleton
fn encode_raw_spinor(text: &str, idf_map: &BTreeMap<String, f64>, dim: usize) -> Vec<f64> {
    let d = dim;
    let mask = d - 1;
    let mut b_word = vec![0.0_f64; d];
    let mut b_bi = vec![0.0_f64; d];
    let mut b_char = vec![0.0_f64; d];
    let mut b_name = vec![0.0_f64; d];

    let words = tokenize_words(text);
    let has_idf = !idf_map.is_empty();

    // Band 0: Sublinear-TF IDF words + 5-char stem prefixes
    let mut tf_map: BTreeMap<&str, u32> = BTreeMap::new();
    for w in &words {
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
        // If word is OOV in a populated corpus, downweight exact-word noise (char/skeleton carries the match!)
        let exact_mult = if in_vocab { 1.0 } else { 0.25 };
        let hw = fnv1a_64(w.as_bytes()) ^ 0x1010_0001;
        add_signed_hash_d(&mut b_word, mask, hw, w_wt * exact_mult);

        // 5-char morphological stem prefix
        if w.is_ascii() && w.len() >= 6 {
            let stem = &w.as_bytes()[..5];
            let hs = fnv1a_64(stem) ^ 0x2020_0002;
            add_signed_hash_d(&mut b_word, mask, hs, 0.42 * w_wt);
        }
        // Consonant skeleton (vowel typo resilience -> placed in morph/char band!)
        if let Some(skel) = consonant_skeleton(w) {
            let hk = fnv1a_64(skel.as_bytes()) ^ 0x3030_0003;
            add_signed_hash_d(&mut b_char, mask, hk, 0.95 * idf.sqrt());
        }
    }

    // Band 1: Non-commutative ordered word bigrams & skip-1 bigrams
    for i in 0..words.len() {
        let idf_i = idf_map.get(&words[i]).copied().unwrap_or(3.5);
        if i + 1 < words.len() {
            let idf_j = idf_map.get(&words[i + 1]).copied().unwrap_or(3.5);
            let mut key = Vec::with_capacity(words[i].len() + words[i + 1].len() + 1);
            key.extend_from_slice(words[i].as_bytes());
            key.push(0x1f);
            key.extend_from_slice(words[i + 1].as_bytes());
            let hb = fnv1a_64(&key) ^ 0x4040_0004;
            add_signed_hash_d(&mut b_bi, mask, hb, 0.80 * (idf_i * idf_j).sqrt());
        }
        if i + 2 < words.len() {
            let idf_k = idf_map.get(&words[i + 2]).copied().unwrap_or(3.5);
            let mut key = Vec::with_capacity(words[i].len() + words[i + 2].len() + 1);
            key.extend_from_slice(words[i].as_bytes());
            key.push(0x1e);
            key.extend_from_slice(words[i + 2].as_bytes());
            let hs = fnv1a_64(&key) ^ 0x5050_0005;
            add_signed_hash_d(&mut b_bi, mask, hs, 0.35 * (idf_i * idf_k).sqrt());
        }
    }

    // Band 2: Boundary-marked char 3/4-grams per content word (1-2 char typo immune!)
    let mut seen_words: BTreeSet<&str> = BTreeSet::new();
    for w in &words {
        if !seen_words.insert(w.as_str()) {
            continue;
        }
        let idf = idf_map.get(w).copied().unwrap_or(4.2);
        let base_wt = idf.powf(0.75);
        let mut padded = Vec::with_capacity(w.chars().count() + 2);
        padded.push('^');
        padded.extend(w.chars());
        padded.push('$');
        for win in [3usize, 4usize] {
            if padded.len() >= win {
                let wt = if win == 3 { 0.55 } else { 0.72 } * base_wt;
                for slice in padded.windows(win) {
                    let mut buf = [0u8; 20];
                    let mut pos = 0;
                    for &c in slice {
                        let mut tmp = [0u8; 4];
                        let b = c.encode_utf8(&mut tmp).as_bytes();
                        if pos + b.len() <= buf.len() {
                            buf[pos..pos + b.len()].copy_from_slice(b);
                            pos += b.len();
                        }
                    }
                    let hg = fnv1a_64(&buf[..pos]) ^ ((win as u64) * 0x6060_0006);
                    add_signed_hash_d(&mut b_char, mask, hg, wt);
                }
            }
        }
    }
    // CJK / non-ASCII character 2-grams when present
    let non_ascii: Vec<char> = text
        .chars()
        .filter(|c| !c.is_ascii() && !c.is_whitespace())
        .collect();
    if non_ascii.len() >= 2 {
        for slice in non_ascii.windows(2) {
            let mut buf = [0u8; 10];
            let mut pos = 0;
            for &c in slice {
                let mut tmp = [0u8; 4];
                let b = c.encode_utf8(&mut tmp).as_bytes();
                buf[pos..pos + b.len()].copy_from_slice(b);
                pos += b.len();
            }
            let hc = fnv1a_64(&buf[..pos]) ^ 0x7070_0007;
            add_signed_hash_d(&mut b_char, mask, hc, 1.15);
        }
    }

    // Band 3: High-salience Proper Names / Numbers / Alphanumeric IDs (both exact & char-3gram!)
    for nm in extract_salient_names_numbers(text) {
        if !is_stop_word(&nm) {
            let in_vocab = !has_idf || idf_map.contains_key(&nm);
            let idf = idf_map.get(&nm).copied().unwrap_or(4.8);
            let hn = fnv1a_64(nm.as_bytes()) ^ 0x8080_0008;
            add_signed_hash_d(
                &mut b_name,
                mask,
                hn,
                if in_vocab { idf } else { 0.30 * idf },
            );
            // Also encode char 3-grams of salient names into b_name so typo'd proper nouns STILL lock
            let chars: Vec<char> = nm.chars().collect();
            if chars.len() >= 3 {
                for slice in chars.windows(3) {
                    let mut buf = [0u8; 12];
                    let mut pos = 0;
                    for &c in slice {
                        let mut tmp = [0u8; 4];
                        let b = c.encode_utf8(&mut tmp).as_bytes();
                        if pos + b.len() <= buf.len() {
                            buf[pos..pos + b.len()].copy_from_slice(b);
                            pos += b.len();
                        }
                    }
                    let hnt = fnv1a_64(&buf[..pos]) ^ 0x8888_0009;
                    add_signed_hash_d(&mut b_name, mask, hnt, 0.45 * idf.sqrt());
                }
            }
        }
    }

    let has_w = l2_normalize_inplace(&mut b_word);
    let has_bi = l2_normalize_inplace(&mut b_bi);
    let has_ch = l2_normalize_inplace(&mut b_char);
    let has_nm = l2_normalize_inplace(&mut b_name);

    // Dynamic OOV-to-morphology coupling: if >25% of query tokens are OOV, boost char/morph band cleanly
    let oov_frac = if tf_map.is_empty() {
        0.0
    } else {
        (oov_count as f64) / (tf_map.len() as f64)
    };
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

    // Exact power-of-2 orthogonal FWHT mixing (ZERO truncation loss!)
    fwht_inplace(&mut out);
    l2_normalize_inplace(&mut out);
    out
}

/// Deflated power iteration for top-`r` eigenpairs `(lambda, u)` of symmetric `d x d` covariance `C`.
fn top_eigenmodes(cov: &[f64], d: usize, r: usize, check: Check<'_>) -> Work<Vec<(f64, Vec<f64>)>> {
    let mut modes: Vec<(f64, Vec<f64>)> = Vec::with_capacity(r);
    let mut c_work = cov.to_vec();
    for m in 0..r.min(d) {
        check()?;
        // Deterministic seed vector per mode
        let mut v = vec![0.0_f64; d];
        let mut s = splitmix64(0x91a2_b3c4_u64.wrapping_add((m as u64 + 1) * 0x9e37_79b9));
        for val in &mut v {
            s = splitmix64(s);
            *val = ((s as f64) / (u64::MAX as f64)) - 0.5;
        }
        // Orthogonalize against found modes
        for (_, u) in &modes {
            let dot: f64 = v.iter().zip(u.iter()).map(|(a, b)| a * b).sum();
            for (vi, &ui) in v.iter_mut().zip(u.iter()) {
                *vi -= dot * ui;
            }
        }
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
            for i in 0..d {
                let row = &c_work[i * d..(i + 1) * d];
                let mut acc = 0.0;
                for j in 0..d {
                    acc += row[j] * v[j];
                }
                w[i] = acc;
            }
            for (_, u) in &modes {
                let dot: f64 = w.iter().zip(u.iter()).map(|(a, b)| a * b).sum();
                for (wi, &ui) in w.iter_mut().zip(u.iter()) {
                    *wi -= dot * ui;
                }
            }
            lam = w.iter().zip(v.iter()).map(|(a, b)| a * b).sum();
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
    Ok(modes)
}

pub struct PhysicsEmbedder {
    pub whitened_vecs: Vec<Vec<f64>>,
    pub mrl_order: Vec<usize>,
}

pub fn dot_f64(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

impl PhysicsEmbedder {
    pub fn build(
        texts: &[String],
        idf: &BTreeMap<String, f64>,
        dim: usize,
        bg_rank: usize,
        check: Check<'_>,
    ) -> Work<Self> {
        let d = dim.clamp(64, FWHT_DIM).next_power_of_two();
        let n = texts.len();
        let rank = bg_rank.min(d / 4).min(n / 8);
        let mut vectors = Vec::with_capacity(n);
        let mut mean = vec![0.0; d];
        let mut cov = if rank > 0 {
            vec![0.0; d * d]
        } else {
            Vec::new()
        };
        for (i, text) in texts.iter().enumerate() {
            if i % 16 == 0 {
                check()?;
            }
            let x = encode_raw_spinor(text, idf, d);
            for (m, xi) in mean.iter_mut().zip(&x) {
                *m += xi;
            }
            for (r, row) in cov.chunks_exact_mut(d).enumerate() {
                for j in r..d {
                    row[j] += x[r] * x[j];
                }
            }
            vectors.push(x);
        }
        let nf = n.max(1) as f64;
        for m in &mut mean {
            *m /= nf;
        }
        if rank > 0 {
            for i in 0..d {
                for j in i..d {
                    let val = cov[i * d + j] / nf - mean[i] * mean[j];
                    cov[i * d + j] = val;
                    cov[j * d + i] = val;
                }
            }
        }
        let modes = top_eigenmodes(&cov, d, rank, check)?;
        let tau = 0.035_f64.max(2.5 / nf);
        let mut coord_var = vec![0.0; d];
        for (i, v) in vectors.iter_mut().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            if n >= 20 {
                for (x, m) in v.iter_mut().zip(&mean) {
                    *x -= 0.35 * m;
                }
            }
            for (lam, u) in &modes {
                let gain = (1.0 - 1.0 / (1.0 + (*lam / tau).max(0.0)).sqrt()).min(0.72);
                let coeff = gain * dot_f64(v, u);
                for (x, ui) in v.iter_mut().zip(u) {
                    *x -= coeff * ui;
                }
            }
            let norm = dot_f64(v, v).sqrt();
            if norm > 1e-12 {
                for x in v.iter_mut() {
                    *x /= norm;
                }
            }
            for (energy, &x) in coord_var.iter_mut().zip(v.iter()) {
                *energy += x * x;
            }
        }
        let mut mrl_order: Vec<_> = (0..d).collect();
        mrl_order.sort_unstable_by(|&a, &b| {
            coord_var[b]
                .total_cmp(&coord_var[a])
                .then_with(|| a.cmp(&b))
        });
        Ok(Self {
            whitened_vecs: vectors,
            mrl_order,
        })
    }
}
