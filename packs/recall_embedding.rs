// Ordered maps, word order and the sequence of additions all affect the last bits of scores.
// Each pack supplies its own SECOND_WEIGHT and normalization threshold.
use crate::corpus::{Check, Work};
use std::collections::{BTreeMap, BTreeSet};

fn fnv1a_64(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn pair_hash(left: &str, separator: u8, right: &str) -> u64 {
    fnv1a_64(left.bytes().chain([separator]).chain(right.bytes()))
}

// Orthogonal Walsh-Hadamard transform. Dimensions are powers of two.
fn fwht_inplace(buf: &mut [f64]) {
    debug_assert!(buf.len().is_power_of_two());
    let mut half = 1;
    while half < buf.len() {
        for block in buf.chunks_exact_mut(2 * half) {
            let (a, b) = block.split_at_mut(half);
            for (x, y) in a.iter_mut().zip(b) {
                (*x, *y) = (*x + *y, *x - *y);
            }
        }
        half *= 2;
    }
    let scale = 1.0 / (buf.len() as f64).sqrt();
    for x in buf {
        *x *= scale;
    }
}

fn add_signed(band: &mut [f64], hash: u64, weight: f64) {
    let mask = band.len() - 1;
    let first = splitmix64(hash);
    let second = splitmix64(first ^ 0x517cc1b727220a95);
    for (h, w) in [(first, weight), (second, weight * SECOND_WEIGHT)] {
        band[(h as usize) & mask] += if h >> 63 == 0 { w } else { -w };
    }
}

// Windows count Unicode scalars. Hash their original UTF-8 bytes without re-encoding them.
fn add_grams(band: &mut [f64], text: &str, width: usize, salt: u64, weight: f64) {
    let bounds = text.char_indices().map(|(i, _)| i).chain([text.len()]);
    for (start, end) in bounds.clone().zip(bounds.skip(width)) {
        add_signed(band, fnv1a_64(text[start..end].bytes()) ^ salt, weight);
    }
}

fn consonant_skeleton(word: &str) -> Option<String> {
    if word.len() < 5 || !word.is_ascii() {
        return None;
    }
    let mut out = String::with_capacity(word.len());
    for (i, ch) in word.chars().enumerate() {
        if i == 0 || !matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u') {
            out.push(ch);
        }
    }
    (out.len() >= 3 && out.len() < word.len()).then_some(out)
}

fn names_and_numbers(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.'))
        .map(|w| w.trim_matches(['.', '-']))
        .filter(|w| w.len() >= 2 && w.chars().any(|c| c.is_uppercase() || c.is_ascii_digit()))
        .map(str::to_lowercase)
        .filter(|w| !is_stop_word(w))
        .collect()
}

fn counts(words: &[String]) -> BTreeMap<&str, u32> {
    let mut counts = BTreeMap::new();
    for word in words {
        *counts.entry(word.as_str()).or_default() += 1;
    }
    counts
}

pub(super) fn encode_raw_spinor(
    text: &str,
    idf_map: &BTreeMap<String, f64>,
    dim: usize,
) -> Vec<f64> {
    let [mut word, mut pairs, mut chars, mut names] = std::array::from_fn(|_| vec![0.0; dim]);
    let words = tokenize_words(text);
    let tf = counts(&words);
    let mut unknown = 0usize;
    for (&token, &count) in &tf {
        let known = idf_map.get(token).copied();
        let oov = known.is_none() && !idf_map.is_empty();
        unknown += usize::from(oov);
        let idf = known.unwrap_or(4.2);
        let weight = (1.0 + f64::from(count).ln()) * idf.powf(1.12);
        let hash = fnv1a_64(token.bytes()) ^ 0x1010_0001;
        add_signed(&mut word, hash, if oov { weight * 0.25 } else { weight });
        if token.is_ascii() && token.len() >= 6 {
            let prefix = fnv1a_64(token.bytes().take(5)) ^ 0x2020_0002;
            add_signed(&mut word, prefix, 0.42 * weight);
        }
        if let Some(skeleton) = consonant_skeleton(token) {
            let hash = fnv1a_64(skeleton.bytes()) ^ 0x3030_0003;
            add_signed(&mut chars, hash, 0.95 * idf.sqrt());
        }
    }

    for (i, left) in words.iter().enumerate() {
        let left_idf = idf_map.get(left).copied().unwrap_or(3.5);
        for (step, sep, salt, weight) in
            [(1, 0x1f, 0x4040_0004, 0.80), (2, 0x1e, 0x5050_0005, 0.35)]
        {
            if let Some(right) = words.get(i + step) {
                let right_idf = idf_map.get(right).copied().unwrap_or(3.5);
                let hash = pair_hash(left, sep, right) ^ salt;
                add_signed(&mut pairs, hash, weight * (left_idf * right_idf).sqrt());
            }
        }
    }

    let mut seen = BTreeSet::new();
    for token in &words {
        if !seen.insert(token) {
            continue;
        }
        let weight = idf_map.get(token).copied().unwrap_or(4.2).powf(0.75);
        let padded = format!("^{token}$");
        for (width, coefficient) in [(3, 0.55), (4, 0.72)] {
            add_grams(
                &mut chars,
                &padded,
                width,
                width as u64 * 0x6060_0006,
                coefficient * weight,
            );
        }
    }
    let unicode: String = text
        .chars()
        .filter(|c| !c.is_ascii() && !c.is_whitespace())
        .collect();
    add_grams(&mut chars, &unicode, 2, 0x7070_0007, 1.15);

    for name in names_and_numbers(text) {
        let known = idf_map.get(&name).copied();
        let idf = known.unwrap_or(4.8);
        let hash = fnv1a_64(name.bytes()) ^ 0x8080_0008;
        let weight = if known.is_none() && !idf_map.is_empty() {
            0.30 * idf
        } else {
            idf
        };
        add_signed(&mut names, hash, weight);
        add_grams(&mut names, &name, 3, 0x8888_0009, 0.45 * idf.sqrt());
    }

    // Shift weight toward character matches as the fraction of unseen words grows.
    let oov = unknown as f64 / tf.len().max(1) as f64;
    let cw = if normalize(&mut word) {
        0.62 * (1.0 - 0.45 * oov)
    } else {
        0.0
    };
    let cp = if normalize(&mut pairs) {
        0.24 * (1.0 - 0.50 * oov)
    } else {
        0.0
    };
    let cc = if normalize(&mut chars) {
        0.56 + 0.34 * oov
    } else {
        0.0
    };
    let cn = if normalize(&mut names) { 0.32 } else { 0.0 };
    for i in 0..dim {
        word[i] = cw * word[i] + cp * pairs[i] + cc * chars[i] + cn * names[i];
    }
    fwht_inplace(&mut word);
    normalize(&mut word);
    word
}

type Mode = (f64, Vec<f64>);

fn orthogonalize(v: &mut [f64], modes: &[Mode]) {
    for (_, u) in modes {
        let dot = dot_f64(v, u);
        for (x, y) in v.iter_mut().zip(u) {
            *x -= dot * y;
        }
    }
}

// Deterministic power iteration with Hotelling deflation. Consume the covariance
// so deflation does not need a second d-by-d matrix.
pub(super) fn top_eigenmodes(
    mut cov: Vec<f64>,
    d: usize,
    rank: usize,
    check: Check<'_>,
) -> Work<Vec<Mode>> {
    let mut modes = Vec::with_capacity(rank);
    let mut w = vec![0.; d];
    for m in 0..rank.min(d) {
        check()?;
        let mut v = vec![0.; d];
        let mut s = splitmix64(0x91a2_b3c4_u64.wrapping_add((m as u64 + 1) * 0x9e37_79b9));
        for x in &mut v {
            s = splitmix64(s);
            *x = s as f64 / u64::MAX as f64 - 0.5;
        }
        orthogonalize(&mut v, &modes);
        let norm = dot_f64(&v, &v).sqrt();
        if norm <= 1e-12 {
            break;
        }
        for x in &mut v {
            *x /= norm;
        }
        let mut lambda = 0.0;
        for _ in 0..18 {
            for (y, row) in w.iter_mut().zip(cov.chunks_exact(d)) {
                *y = dot_f64(row, &v);
            }
            orthogonalize(&mut w, &modes);
            lambda = dot_f64(&w, &v);
            let norm = dot_f64(&w, &w).sqrt();
            if norm <= 1e-12 {
                break;
            }
            for (x, y) in v.iter_mut().zip(&w) {
                *x = y / norm;
            }
        }
        if lambda <= 1e-10 {
            break;
        }
        for (row, x) in cov.chunks_exact_mut(d).zip(&v) {
            let scale = lambda * x;
            for (a, y) in row.iter_mut().zip(&v) {
                *a -= scale * y;
            }
        }
        modes.push((lambda, v));
    }
    Ok(modes)
}

pub(super) fn whiten(v: &mut [f64], modes: &[Mode], n: usize) -> f64 {
    let tau = 0.035_f64.max(2.5 / n.max(1) as f64);
    for (lambda, u) in modes {
        let gain = (1.0 - 1.0 / (1.0 + (*lambda / tau).max(0.0)).sqrt()).min(0.72);
        let coeff = gain * dot_f64(v, u);
        for (x, y) in v.iter_mut().zip(u) {
            *x -= coeff * y;
        }
    }
    let norm = dot_f64(v, v).sqrt();
    if norm > 1e-12 {
        for x in v {
            *x /= norm;
        }
    }
    norm
}
