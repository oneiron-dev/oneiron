//! Windowed ColPhys and round-two feedback use the same room whitening.
use super::encode::{encode_5band_spinor, tokenize_lemmas};
use super::{PhysicsEmbedder, idf};
use crate::corpus::{Check, Work};
use crate::math::normalize;
use std::collections::{BTreeMap, BTreeSet};

pub struct LemmaSpanIndex {
    pub lemma_idf: BTreeMap<String, f64>,
    lemma_postings: BTreeMap<String, Vec<(usize, u32)>>,
    doc_lemma_seqs: Vec<Vec<String>>,
}

impl LemmaSpanIndex {
    pub fn build(texts: &[String], check: Check<'_>) -> Work<Self> {
        let mut lemma_postings: BTreeMap<String, Vec<(usize, u32)>> = BTreeMap::new();
        let mut doc_lemma_seqs = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            let seq = tokenize_lemmas(text);
            let mut counts = BTreeMap::new();
            for term in &seq {
                *counts.entry(term).or_insert(0) += 1;
            }
            for (term, tf) in counts {
                lemma_postings
                    .entry(term.clone())
                    .or_default()
                    .push((i, tf));
            }
            doc_lemma_seqs.push(seq);
        }
        let lemma_idf = lemma_postings
            .iter()
            .map(|(t, p)| (t.clone(), idf(texts.len(), p.len())))
            .collect();
        Ok(Self {
            lemma_idf,
            lemma_postings,
            doc_lemma_seqs,
        })
    }
}

/// Splits long documents (`> 42` words) into overlapping `36`-word passage windows (stride `20`,
/// capped at `14` windows) and embeds each window through the room's `soft_zca_bg` whitened
/// `PhysicsEmbedder`. Eliminates single-vector pooling smearing on long multi-hundred-word turns!
pub struct PhysMaxSimIndex {
    pub dim: usize,
    pub doc_windows: Vec<Vec<Vec<f64>>>,
}

fn split_passage_windows(
    text: &str,
    win_words: usize,
    stride: usize,
    max_wins: usize,
) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() <= win_words + 6 {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < words.len() && out.len() < max_wins {
        let end = (start + win_words).min(words.len());
        out.push(words[start..end].join(" "));
        if end >= words.len() {
            break;
        }
        start += stride;
    }
    out
}

impl PhysMaxSimIndex {
    pub fn build(
        texts: &[String],
        raw_idf: &BTreeMap<String, f64>,
        lemma_idf: &BTreeMap<String, f64>,
        embedder: &PhysicsEmbedder,
        check: Check<'_>,
    ) -> Work<Self> {
        let dim = embedder.dim;
        let mut doc_windows = Vec::with_capacity(texts.len());
        for (i, t) in texts.iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            let wins = split_passage_windows(t, 36, 20, 14);
            if wins.len() == 1 {
                // Short claim: fast path — project 5-band spinor through room's soft_zca_bg!
                let raw5 = encode_5band_spinor(t, raw_idf, lemma_idf, dim);
                let wvec = embedder.whiten_raw_vector(&raw5);
                // Keep blend with exact room whitened vec so short docs stay aligned
                let mut v = vec![0.0_f64; dim];
                for c in 0..dim {
                    v[c] = 0.55 * wvec[c] + 0.45 * embedder.whitened_vecs[i][c];
                }
                normalize(&mut v);
                doc_windows.push(vec![v]);
            } else {
                let mut wvecs = Vec::with_capacity(wins.len());
                for wtxt in wins {
                    let raw5 = encode_5band_spinor(&wtxt, raw_idf, lemma_idf, dim);
                    let wvec = embedder.whiten_raw_vector(&raw5);
                    wvecs.push(wvec);
                }
                doc_windows.push(wvecs);
            }
        }
        Ok(Self { dim, doc_windows })
    }

    /// Scores every active document by `0.80 * max_window_sim + 0.20 * second_window_sim`
    /// over 5-band whitened spinors (plus query-facet maxsim when the query splits cleanly!).
    pub fn search(
        &self,
        question: &str,
        raw_idf: &BTreeMap<String, f64>,
        lemma_idf: &BTreeMap<String, f64>,
        embedder: &PhysicsEmbedder,
        rows: usize,
    ) -> Vec<(usize, f32)> {
        let q_raw5 = encode_5band_spinor(question, raw_idf, lemma_idf, self.dim);
        let q_w = embedder.whiten_raw_vector(&q_raw5);

        // Also build up to 3 salient query sub-clause vectors for multi-part questions
        let clauses: Vec<String> = question
            .split(|c: char| matches!(c, ',' | ';' | '?' | '\n'))
            .map(|s| s.trim().to_string())
            .filter(|s| s.split_whitespace().count() >= 4)
            .take(3)
            .collect();
        let q_sub: Vec<Vec<f64>> = if clauses.len() >= 2 {
            clauses
                .iter()
                .map(|c| {
                    let r = encode_5band_spinor(c, raw_idf, lemma_idf, self.dim);
                    embedder.whiten_raw_vector(&r)
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut scores: Vec<(usize, f32)> = Vec::with_capacity(self.doc_windows.len());
        for (doc_id, wins) in self.doc_windows.iter().enumerate() {
            if wins.is_empty() {
                continue;
            }
            let mut best1 = f64::NEG_INFINITY;
            let mut best2 = f64::NEG_INFINITY;
            for wv in wins {
                let s = crate::math::dot_f64(&q_w, wv);
                if s > best1 {
                    best2 = best1;
                    best1 = s;
                } else if s > best2 {
                    best2 = s;
                }
            }
            let mut score = if wins.len() > 1 && best2 > f64::NEG_INFINITY {
                0.80 * best1 + 0.20 * best2
            } else {
                best1
            };
            if !q_sub.is_empty() {
                let mut sub_sum = 0.0;
                for qv in &q_sub {
                    let mut ms = f64::NEG_INFINITY;
                    for wv in wins {
                        let s = crate::math::dot_f64(qv, wv);
                        if s > ms {
                            ms = s;
                        }
                    }
                    sub_sum += ms.max(0.0);
                }
                score = 0.72 * score + 0.28 * (sub_sum / q_sub.len() as f64);
            }
            if score > 0.0 {
                scores.push((doc_id, score as f32));
            }
        }
        scores.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        scores.truncate(rows);
        scores
    }
}
/// Round-2 Pseudo-Relevance Feedback (`Next::Again` in Oneiron!):
/// Given Round-1 top hits (strictly from the caller's own isolated `F-T1-09` partition!),
/// 1) shifts the whitened query spinor toward the top-`k` whitened centroid (`q_r2 = norm(q + β μ_pos)`),
/// 2) extracts high-IDF RM3 bridge lemmas appearing in ≥2 of the top-8 Round-1 hits,
/// and scores the partition cleanly to rescue zero-lexical-overlap / indirect-terminology claims!
pub fn run_phys_prf_round2(
    question: &str,
    r1_top: &[(usize, f32)],
    embedder: &PhysicsEmbedder,
    lemma_idx: &LemmaSpanIndex,
    raw_idf: &BTreeMap<String, f64>,
    rows: usize,
) -> Vec<(usize, f32)> {
    if r1_top.is_empty() || embedder.n_active == 0 {
        return Vec::new();
    }
    let d = embedder.dim;
    let q_emb = embedder.embed_query(question, raw_idf);

    // 1. Rocchio expansion in whitened S^{D-1}
    let k_pos = r1_top.len().min(6);
    let mut pos_c = vec![0.0_f64; d];
    let mut w_sum = 0.0;
    for (rank, &(doc_id, _)) in r1_top.iter().take(k_pos).enumerate() {
        if doc_id < embedder.whitened_vecs.len() {
            let wt = 1.0 / (1.0 + 0.45 * (rank as f64));
            w_sum += wt;
            let v = &embedder.whitened_vecs[doc_id];
            for i in 0..d {
                pos_c[i] += wt * v[i];
            }
        }
    }
    if w_sum > 1e-9 {
        for x in &mut pos_c {
            *x /= w_sum;
        }
        normalize(&mut pos_c);
    }

    let mut q_r2 = vec![0.0_f64; d];
    for i in 0..d {
        q_r2[i] = 0.64 * q_emb.whitened[i] + 0.56 * pos_c[i];
    }
    normalize(&mut q_r2);

    // 2. RM3 Rare-Bridge Lemma Extraction from top-8 Round-1 hits
    let q_lems: BTreeSet<String> = tokenize_lemmas(question).into_iter().collect();
    let mut bridge_acc: BTreeMap<&str, (u32, f64)> = BTreeMap::new();
    for (rank, &(doc_id, _)) in r1_top.iter().take(8).enumerate() {
        if doc_id >= lemma_idx.doc_lemma_seqs.len() {
            continue;
        }
        let doc_wt = 1.0 / (1.0 + 0.35 * (rank as f64));
        let mut seen_d: BTreeSet<&str> = BTreeSet::new();
        for lem in &lemma_idx.doc_lemma_seqs[doc_id] {
            if !q_lems.contains(lem) && seen_d.insert(lem.as_str()) {
                let idf = lemma_idx.lemma_idf.get(lem).copied().unwrap_or(0.0);
                if idf >= 2.2 {
                    let e = bridge_acc.entry(lem.as_str()).or_insert((0, 0.0));
                    e.0 += 1;
                    e.1 += doc_wt * idf;
                }
            }
        }
    }
    let mut bridges: Vec<(&str, f64)> = bridge_acc
        .into_iter()
        .filter(|&(_, (cnt, _))| cnt >= 2)
        .map(|(t, (_, sc))| (t, sc))
        .collect();
    bridges.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    bridges.truncate(10);

    let mut rm3_scores: BTreeMap<usize, f64> = BTreeMap::new();
    let bridge_norm: f64 = bridges.iter().map(|x| x.1).sum::<f64>().max(1e-6);
    for (term, wt) in bridges {
        if let Some(list) = lemma_idx.lemma_postings.get(term) {
            let bw = wt / bridge_norm;
            for &(doc_id, tf) in list {
                *rm3_scores.entry(doc_id).or_insert(0.0) += bw * (1.0 + f64::from(tf).ln());
            }
        }
    }

    // Combine whitened Rocchio cosine + RM3 bridge expansion
    let mut scores: Vec<(usize, f32)> = Vec::with_capacity(embedder.n_active);
    for (doc_id, dv) in embedder.whitened_vecs.iter().enumerate() {
        if dv.is_empty() {
            continue;
        }
        let cos = crate::math::dot_f64(&q_r2, dv);
        let rm3 = rm3_scores.get(&doc_id).copied().unwrap_or(0.0);
        let comb = cos + 0.28 * rm3;
        if comb > 0.02 {
            scores.push((doc_id, comb as f32));
        }
    }
    scores.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    scores.truncate(rows);
    scores
}
