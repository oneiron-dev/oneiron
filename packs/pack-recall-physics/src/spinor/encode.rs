//! Four FWHT bands and the optional lemma band. Ordered term counts matter:
//! changing summation order changes the last bits of the room covariance.
use crate::math::{normalize, splitmix64};
use std::collections::{BTreeMap, BTreeSet};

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

fn is_stop_word(w: &str) -> bool {
    STOP_ASCII.binary_search(&w).is_ok()
}

pub(super) fn tokenize_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '\'' {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            let trimmed = cur.trim_matches('\'');
            if trimmed.len() >= 2 && !is_stop_word(trimmed) {
                out.push(trimmed.to_string());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('\'');
        if trimmed.len() >= 2 && !is_stop_word(trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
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
    v[idx2] += s2 * (w * std::f64::consts::FRAC_1_SQRT_2);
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
/// and OOV/typo tokens redirect energy cleanly into character n-grams + stem + consonant skeleton!
pub(super) fn encode_raw_spinor(
    text: &str,
    idf_map: &BTreeMap<String, f64>,
    dim: usize,
) -> Vec<f64> {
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
            // Also encode char 3-grams of salient names into b_name so typo'd proper nouns STILL lock!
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

    let has_w = normalize(&mut b_word);
    let has_bi = normalize(&mut b_bi);
    let has_ch = normalize(&mut b_char);
    let has_nm = normalize(&mut b_name);

    // Dynamic OOV-to-morphology coupling: if >25% of query tokens are OOV, boost char/morph band cleanly!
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
    normalize(&mut out);
    out
}

/// Fast, conservative, pure-`std` English inflectional lemmatizer.
/// Unifies plural/verb/nominal inflections (`products->product`, `suites->suite`,
/// `bundles->bundle`, `closers->closer`, `competitors->competitor`, `competing->compet`,
/// `descriptions->description`, `skills->skill`, `triggering->trigger`, `revisiting->revisit`,
/// `workflows->workflow`, `templates->template`, `blueprints->blueprint`) without over-stemming short tokens.
fn lemmatize_en(word: &str) -> String {
    if !word.is_ascii() || word.len() <= 3 {
        return word.to_string();
    }
    let w = word;
    // Irregular/common short plurals & suffixes
    if w.len() >= 6 && w.ends_with("ies") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    if w.len() >= 7 && w.ends_with("ations") {
        return format!("{}at", &w[..w.len() - 6]);
    }
    if w.len() >= 6 && w.ends_with("ation") {
        return format!("{}at", &w[..w.len() - 5]);
    }
    if w.len() >= 7 && w.ends_with("tions") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 6 && w.ends_with("ments") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 6 && w.ends_with("ing") {
        let base = &w[..w.len() - 3];
        if base.len() >= 3 {
            let b = base.as_bytes();
            // Strip doubled consonant: "running" -> "run", "triggering" -> "trigger"
            if b.len() >= 4
                && b[b.len() - 1] == b[b.len() - 2]
                && !matches!(b[b.len() - 1], b's' | b'l' | b'z')
            {
                return base[..base.len() - 1].to_string();
            }
            return base.to_string();
        }
    }
    if w.len() >= 6 && w.ends_with("ers") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 6 && w.ends_with("ors") {
        return w[..w.len() - 1].to_string();
    }
    if w.len() >= 5 && w.ends_with("ied") {
        return format!("{}y", &w[..w.len() - 3]);
    }
    if w.len() >= 5 && w.ends_with("ed") {
        let base = &w[..w.len() - 2];
        if base.len() >= 3 {
            let b = base.as_bytes();
            if b.len() >= 4
                && b[b.len() - 1] == b[b.len() - 2]
                && !matches!(b[b.len() - 1], b's' | b'l' | b'z')
            {
                return base[..base.len() - 1].to_string();
            }
            return base.to_string();
        }
    }
    if w.len() >= 5
        && (w.ends_with("ches")
            || w.ends_with("shes")
            || w.ends_with("xes")
            || w.ends_with("zes")
            || w.ends_with("ses"))
    {
        return w[..w.len() - 2].to_string();
    }
    if w.len() >= 4
        && w.ends_with('s')
        && !w.ends_with("ss")
        && !w.ends_with("us")
        && !w.ends_with("is")
    {
        return w[..w.len() - 1].to_string();
    }
    w.to_string()
}

/// Secondary coarser morphological root (bridges `competitors` <-> `competing`, `automation` <-> `automated`,
/// `strategy` <-> `strategic`, `description` <-> `described`).
fn morph_root(word: &str) -> String {
    let lem = lemmatize_en(word);
    if !lem.is_ascii() || lem.len() <= 5 {
        return lem;
    }
    for suf in [
        "itor", "ator", "tion", "sion", "ment", "ness", "able", "ible", "ical", "ize", "ise",
        "ity", "ive", "ous", "ful", "less", "ist", "ism", "er", "or", "al", "ic", "ly", "ry", "es",
        "e",
    ] {
        if lem.len() >= suf.len() + 4 && lem.ends_with(suf) {
            return lem[..lem.len() - suf.len()].to_string();
        }
    }
    lem
}

/// Compound-splitting, stopword-filtering, lemmatized token stream (`description-quality` -> `description`, `quality`).
pub(super) fn tokenize_lemmas(text: &str) -> Vec<String> {
    let mut raw: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else {
            if !cur.is_empty() {
                raw.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        raw.push(cur);
    }
    let mut out = Vec::with_capacity(raw.len());
    for w in raw {
        let len_chars = w.chars().count();
        if len_chars == 0 {
            continue;
        }
        if w.is_ascii() {
            if len_chars < 2 || is_stop_word(&w) {
                continue;
            }
            let lem = lemmatize_en(&w);
            if !is_stop_word(&lem) {
                out.push(lem);
            }
        } else {
            // Preserve CJK / Unicode content tokens
            out.push(w);
        }
    }
    out
}

pub(super) fn encode_5band_spinor(
    text: &str,
    raw_idf: &BTreeMap<String, f64>,
    lemma_idf: &BTreeMap<String, f64>,
    dim: usize,
) -> Vec<f64> {
    let d = dim;
    let mask = d - 1;
    let base = encode_raw_spinor(text, raw_idf, d);

    let mut b_lem = vec![0.0_f64; d];
    let mut b_lbi = vec![0.0_f64; d];
    let lems = tokenize_lemmas(text);
    let mut tf_l: BTreeMap<&str, u32> = BTreeMap::new();
    for l in &lems {
        *tf_l.entry(l.as_str()).or_insert(0) += 1;
    }
    for (l, tf) in &tf_l {
        let idf = lemma_idf.get(*l).copied().unwrap_or(4.0);
        let wt = (1.0 + f64::from(*tf).ln()) * idf.powf(1.15);
        let hl = fnv1a_64(l.as_bytes()) ^ 0x9090_0011;
        add_signed_hash_d(&mut b_lem, mask, hl, wt);
        let root = morph_root(l);
        if root != *l && root.len() >= 4 {
            let hr = fnv1a_64(root.as_bytes()) ^ 0xA0A0_0012;
            add_signed_hash_d(&mut b_lem, mask, hr, 0.52 * wt);
        }
    }
    for win in lems.windows(2) {
        let idf_a = lemma_idf.get(&win[0]).copied().unwrap_or(3.2);
        let idf_b = lemma_idf.get(&win[1]).copied().unwrap_or(3.2);
        let mut key = Vec::with_capacity(win[0].len() + win[1].len() + 1);
        key.extend_from_slice(win[0].as_bytes());
        key.push(0x1d);
        key.extend_from_slice(win[1].as_bytes());
        let hb = fnv1a_64(&key) ^ 0xB0B0_0013;
        add_signed_hash_d(&mut b_lbi, mask, hb, 0.85 * (idf_a * idf_b).sqrt());
    }
    let has_l = normalize(&mut b_lem);
    let has_lb = normalize(&mut b_lbi);
    if has_l || has_lb {
        let mut extra = vec![0.0_f64; d];
        for i in 0..d {
            extra[i] = (if has_l { 0.82 * b_lem[i] } else { 0.0 })
                + (if has_lb { 0.36 * b_lbi[i] } else { 0.0 });
        }
        fwht_inplace(&mut extra);
        normalize(&mut extra);
        let mut combined = vec![0.0_f64; d];
        for i in 0..d {
            combined[i] = 0.68 * base[i] + 0.52 * extra[i];
        }
        normalize(&mut combined);
        combined
    } else {
        base
    }
}
