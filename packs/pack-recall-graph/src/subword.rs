use crate::terms::{
    extract_char_ngrams, is_stop_word, stem_en_deep, strip_prefix_en, tokenize_content_raw,
    within_edit_distance_1,
};
use std::collections::{BTreeMap, BTreeSet};

/// Pure-`std` inverted index combining:
///   (a) Deep iterative English stems + prefix-stripped roots (`stem_en_deep`, `strip_prefix_en`),
///   (b) Boundary-marked character 4-gram & 5-gram BM25+ (`IDF^1.35`).
/// Resilient to BOTH derivational morphology (`accountable <-> accountability`, `redesign <-> design`)
/// AND 1-char typos, with exact `erase_doc` DF downdate
pub struct SubwordMorphIndex {
    pub n_docs: usize,
    pub n_active: usize,
    pub active: Vec<bool>,
    pub stem_postings: BTreeMap<String, Vec<(usize, u32)>>,
    pub stem_df: BTreeMap<String, usize>,
    pub ngram_postings: BTreeMap<String, Vec<(usize, u32)>>,
    pub ngram_df: BTreeMap<String, usize>,
    pub doc_stem_len: Vec<f64>,
    pub doc_ngram_len: Vec<f64>,
    pub total_stem_len: f64,
    pub total_ngram_len: f64,
    pub avg_stem_len: f64,
    pub avg_ngram_len: f64,
    pub doc_stems: Vec<Vec<(String, u32)>>,
    pub doc_ngrams: Vec<Vec<String>>,
}

impl SubwordMorphIndex {
    pub fn build(texts: &[String]) -> Self {
        let n_docs = texts.len();
        let mut stem_postings: BTreeMap<String, Vec<(usize, u32)>> = BTreeMap::new();
        let mut ngram_postings: BTreeMap<String, Vec<(usize, u32)>> = BTreeMap::new();
        let mut doc_stem_len = Vec::with_capacity(n_docs);
        let mut doc_ngram_len = Vec::with_capacity(n_docs);
        let mut doc_stems: Vec<Vec<(String, u32)>> = Vec::with_capacity(n_docs);
        let mut doc_ngrams: Vec<Vec<String>> = Vec::with_capacity(n_docs);

        for (doc_id, txt) in texts.iter().enumerate() {
            let raw = tokenize_content_raw(txt);
            let mut st_tf: BTreeMap<String, u32> = BTreeMap::new();
            let mut ng_tf: BTreeMap<String, u32> = BTreeMap::new();
            let mut st_total = 0u32;
            let mut ng_total = 0u32;

            for w in &raw {
                let s = stem_en_deep(w);
                if !s.is_empty() && !is_stop_word(&s) {
                    *st_tf.entry(s.clone()).or_insert(0) += 1;
                    st_total += 1;
                }
                if let Some(stripped) = strip_prefix_en(w) {
                    let sp = stem_en_deep(&stripped);
                    if !sp.is_empty() && sp != s && !is_stop_word(&sp) {
                        *st_tf.entry(sp).or_insert(0) += 1;
                        st_total += 1;
                    }
                }
                for ng in extract_char_ngrams(w) {
                    *ng_tf.entry(ng).or_insert(0) += 1;
                    ng_total += 1;
                }
            }
            doc_stem_len.push(f64::from(st_total.max(1)));
            doc_ngram_len.push(f64::from(ng_total.max(1)));
            let mut pairs: Vec<(String, u32)> = Vec::with_capacity(st_tf.len());
            for (k, c) in st_tf {
                stem_postings
                    .entry(k.clone())
                    .or_default()
                    .push((doc_id, c));
                pairs.push((k, c));
            }
            doc_stems.push(pairs);
            let mut ng_keys: Vec<String> = Vec::with_capacity(ng_tf.len());
            for (k, c) in ng_tf {
                ngram_postings
                    .entry(k.clone())
                    .or_default()
                    .push((doc_id, c));
                ng_keys.push(k);
            }
            doc_ngrams.push(ng_keys);
        }

        let stem_df: BTreeMap<String, usize> = stem_postings
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect();
        let ngram_df: BTreeMap<String, usize> = ngram_postings
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect();
        let total_stem_len = doc_stem_len.iter().sum::<f64>();
        let total_ngram_len = doc_ngram_len.iter().sum::<f64>();
        let avg_stem_len = (total_stem_len / (n_docs.max(1) as f64)).max(1.0);
        let avg_ngram_len = (total_ngram_len / (n_docs.max(1) as f64)).max(1.0);

        Self {
            n_docs,
            n_active: n_docs,
            active: vec![true; n_docs],
            stem_postings,
            stem_df,
            ngram_postings,
            ngram_df,
            doc_stem_len,
            doc_ngram_len,
            total_stem_len,
            total_ngram_len,
            avg_stem_len,
            avg_ngram_len,
            doc_stems,
            doc_ngrams,
        }
    }

    #[inline]
    pub fn stem_idf(&self, s: &str) -> f64 {
        let nf = self.n_active.max(1) as f64;
        let df = self.stem_df.get(s).copied().unwrap_or(0) as f64;
        if df <= 0.0 {
            ((nf + 0.5) / 1.5 + 1.0).ln()
        } else {
            ((nf - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.05)
        }
    }

    #[inline]
    fn ngram_idf(&self, g: &str) -> f64 {
        let nf = self.n_active.max(1) as f64;
        let df = self.ngram_df.get(g).copied().unwrap_or(0) as f64;
        if df <= 0.0 {
            0.0
        } else {
            ((nf - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.05)
        }
    }

    pub fn erase_doc(&mut self, doc_id: usize) {
        if doc_id >= self.n_docs || !self.active[doc_id] {
            return;
        }
        self.active[doc_id] = false;
        self.n_active = self.n_active.saturating_sub(1);
        self.total_stem_len = (self.total_stem_len - self.doc_stem_len[doc_id]).max(0.0);
        self.total_ngram_len = (self.total_ngram_len - self.doc_ngram_len[doc_id]).max(0.0);
        self.avg_stem_len = if self.n_active > 0 {
            (self.total_stem_len / (self.n_active as f64)).max(1.0)
        } else {
            1.0
        };
        self.avg_ngram_len = if self.n_active > 0 {
            (self.total_ngram_len / (self.n_active as f64)).max(1.0)
        } else {
            1.0
        };
        for (st, _) in &self.doc_stems[doc_id] {
            if let Some(df) = self.stem_df.get_mut(st) {
                *df = df.saturating_sub(1);
            }
        }
        for ng in &self.doc_ngrams[doc_id] {
            if let Some(df) = self.ngram_df.get_mut(ng) {
                *df = df.saturating_sub(1);
            }
        }
        self.doc_stems[doc_id].clear();
        self.doc_ngrams[doc_id].clear();
    }

    /// Searches with combined deep-stem BM25+ (`IDF^1.45`) and char 4/5-gram BM25+ (`IDF^1.35`).
    pub fn search(&self, query: &str, top_k: usize) -> Vec<(usize, f32)> {
        let raw = tokenize_content_raw(query);
        if raw.is_empty() || self.n_active == 0 {
            return Vec::new();
        }
        let mut q_stems: Vec<(String, f64)> = Vec::new();
        let mut seen_s: BTreeSet<String> = BTreeSet::new();
        let mut q_ngrams: BTreeMap<String, f64> = BTreeMap::new();

        for w in &raw {
            let s = stem_en_deep(w);
            if !s.is_empty() && !is_stop_word(&s) && seen_s.insert(s.clone()) {
                q_stems.push((s, 1.0));
            }
            if let Some(stripped) = strip_prefix_en(w) {
                let sp = stem_en_deep(&stripped);
                if !sp.is_empty() && !is_stop_word(&sp) && seen_s.insert(sp.clone()) {
                    q_stems.push((sp, 0.85));
                }
            }
            for ng in extract_char_ngrams(w) {
                let idf = self.ngram_idf(&ng);
                if idf > 0.8 {
                    *q_ngrams.entry(ng).or_insert(0.0) += 1.0;
                }
            }
        }

        let mut scores: BTreeMap<usize, f64> = BTreeMap::new();
        let mut matched_stem_idf: BTreeMap<usize, f64> = BTreeMap::new();
        let mut total_stem_idf = 0.0_f64;

        // 1. Deep-stem + prefix-stripped BM25+ (with super-linear IDF^1.45!)
        let k1 = 1.35;
        let b = 0.45;
        let delta = 0.45;
        for (st, q_wt) in &q_stems {
            let idf = self.stem_idf(st);
            let w_idf = idf.powf(1.45) * q_wt;
            total_stem_idf += idf * q_wt;
            if self.stem_df.get(st).copied().unwrap_or(0) > 0 {
                if let Some(plist) = self.stem_postings.get(st) {
                    for &(doc_id, tf) in plist {
                        if !self.active[doc_id] {
                            continue;
                        }
                        let tff = f64::from(tf);
                        let denom = tff
                            + k1 * (1.0 - b + b * self.doc_stem_len[doc_id] / self.avg_stem_len);
                        let bm = (tff * (k1 + 1.0)) / denom + delta;
                        *scores.entry(doc_id).or_insert(0.0) += 1.25 * w_idf * bm;
                        *matched_stem_idf.entry(doc_id).or_insert(0.0) += idf * q_wt;
                    }
                }
            } else if st.len() >= 5 {
                // Edit-1 fallback over active stems for typo resilience
                for (cand_st, plist) in &self.stem_postings {
                    if self.stem_df.get(cand_st).copied().unwrap_or(0) > 0
                        && cand_st.len().abs_diff(st.len()) <= 1
                        && cand_st.as_bytes().first() == st.as_bytes().first()
                        && within_edit_distance_1(st, cand_st)
                    {
                        let cid = self.stem_idf(cand_st);
                        let cw = 0.72 * cid.powf(1.45) * q_wt;
                        for &(doc_id, tf) in plist {
                            if !self.active[doc_id] {
                                continue;
                            }
                            let tff = f64::from(tf);
                            let denom = tff
                                + k1 * (1.0 - b
                                    + b * self.doc_stem_len[doc_id] / self.avg_stem_len);
                            let bm = (tff * (k1 + 1.0)) / denom + delta;
                            *scores.entry(doc_id).or_insert(0.0) += cw * bm;
                            *matched_stem_idf.entry(doc_id).or_insert(0.0) += 0.72 * cid * q_wt;
                        }
                    }
                }
            }
        }

        // 2. Character 4/5-gram BM25+ (top 40 by IDF)
        let mut ng_ranked: Vec<(String, f64, f64)> = q_ngrams
            .into_iter()
            .map(|(g, cnt)| {
                let idf = self.ngram_idf(&g);
                (g, idf, cnt.min(2.0))
            })
            .filter(|(_, idf, _)| *idf > 1.0)
            .collect();
        ng_ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ng_ranked.truncate(40);

        let ng_norm = (ng_ranked.len().max(1) as f64).sqrt();
        for (ng, idf, cnt) in &ng_ranked {
            let w_ng = 0.48 * idf.powf(1.35) * cnt / ng_norm;
            if let Some(plist) = self.ngram_postings.get(ng) {
                // Guard ultra-common n-grams (> 33% of active corpus) using exact active `ngram_df` & `n_active`
                let ndf = self.ngram_df.get(ng).copied().unwrap_or(0);
                if ndf == 0 || ndf * 3 > self.n_active.max(10) {
                    continue;
                }
                for &(doc_id, tf) in plist {
                    if !self.active[doc_id] {
                        continue;
                    }
                    let tff = f64::from(tf);
                    let denom = tff
                        + 1.4
                            * (1.0 - 0.40 + 0.40 * self.doc_ngram_len[doc_id] / self.avg_ngram_len);
                    let bm = (tff * 2.4) / denom + 0.25;
                    *scores.entry(doc_id).or_insert(0.0) += w_ng * bm;
                }
            }
        }

        // 3. Stem IDF coverage multiplier (rewards covering multiple distinct rare query stems!)
        let inv_tot = 1.0 / total_stem_idf.max(1e-6);
        let mut out: Vec<(usize, f32)> = scores
            .into_iter()
            .map(|(id, sc)| {
                let cov = (matched_stem_idf.get(&id).copied().unwrap_or(0.0) * inv_tot).min(1.0);
                let final_sc = sc * (0.72 + 0.52 * cov);
                (id, final_sc as f32)
            })
            .collect();
        out.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.truncate(top_k);
        out
    }
}

/// Pure-`std` Round-2 Sparse RM3 Pseudo-Relevance Feedback over deep stems:
/// mixes original query stems (`0.64`) with high-IDF expansion stems extracted from the
/// top-`n_fb` fused Round-1 documents (`0.36`, weighted by softmax `P(d|q) * tf/len * IDF`).
/// Strictly operates inside the caller's isolated `ScopePartitionKey` partition
pub fn run_rm3_lexical_round2(
    query: &str,
    fb_docs: &[(usize, f64)],
    subword_idx: &SubwordMorphIndex,
    n_fb: usize,
    n_exp_terms: usize,
    top_k: usize,
) -> Vec<(usize, f32)> {
    if fb_docs.is_empty() || subword_idx.n_active == 0 {
        return Vec::new();
    }
    let q_raw = tokenize_content_raw(query);
    let mut q_model: BTreeMap<String, f64> = BTreeMap::new();
    let mut q_tot = 0.0_f64;
    for w in &q_raw {
        let s = stem_en_deep(w);
        if !s.is_empty() && !is_stop_word(&s) {
            let idf = subword_idx.stem_idf(&s);
            *q_model.entry(s).or_insert(0.0) += idf;
            q_tot += idf;
        }
    }
    if q_tot > 1e-9 {
        for v in q_model.values_mut() {
            *v /= q_tot;
        }
    }

    // Softmax weights P(d | q) over top-n_fb active feedback documents
    let active_fb: Vec<(usize, f64)> = fb_docs
        .iter()
        .copied()
        .filter(|&(id, _)| id < subword_idx.n_docs && subword_idx.active[id])
        .take(n_fb)
        .collect();
    if active_fb.is_empty() {
        return Vec::new();
    }
    let max_s = active_fb
        .iter()
        .map(|x| x.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut d_probs: Vec<(usize, f64)> = active_fb
        .iter()
        .map(|&(id, s)| (id, ((s - max_s) * 1.4).clamp(-12.0, 0.0).exp()))
        .collect();
    let p_sum: f64 = d_probs.iter().map(|x| x.1).sum::<f64>().max(1e-9);
    for (_, p) in &mut d_probs {
        *p /= p_sum;
    }

    // RM1 feedback distribution P(w | F) = sum_d P(d | q) * P(w | d) * IDF(w)
    let mut fb_terms: BTreeMap<String, f64> = BTreeMap::new();
    let mut fb_doc_cnt: BTreeMap<String, usize> = BTreeMap::new();
    for &(doc_id, pd) in &d_probs {
        let dlen = subword_idx.doc_stem_len[doc_id].max(1.0);
        for (st, tf) in &subword_idx.doc_stems[doc_id] {
            if st.len() < 3 || is_stop_word(st) {
                continue;
            }
            let df = subword_idx.stem_df.get(st).copied().unwrap_or(0);
            if df == 0 || df * 5 > subword_idx.n_active.max(20) {
                continue; // Exclude overly generic stems from RM3 expansion
            }
            let idf = subword_idx.stem_idf(st);
            let pw_d = f64::from(*tf) / dlen;
            *fb_terms.entry(st.clone()).or_insert(0.0) += pd * pw_d * idf.powf(1.25);
            *fb_doc_cnt.entry(st.clone()).or_insert(0) += 1;
        }
    }

    // Keep top-n_exp_terms expansion terms (preferring terms echoed by >= 2 feedback docs when corpus is large)
    let mut exp_list: Vec<(f64, String)> = fb_terms
        .into_iter()
        .map(|(st, sc)| {
            let c = fb_doc_cnt.get(&st).copied().unwrap_or(1);
            let co_boost = if c >= 2 { 1.35 } else { 1.0 };
            (sc * co_boost, st)
        })
        .collect();
    exp_list.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    exp_list.truncate(n_exp_terms);

    let exp_sum: f64 = exp_list.iter().map(|x| x.0).sum::<f64>().max(1e-9);
    // RM3 interpolation: 0.64 original query + 0.36 feedback expansion
    let mut rm3_weights: BTreeMap<String, f64> = BTreeMap::new();
    for (st, w) in q_model {
        *rm3_weights.entry(st).or_insert(0.0) += 0.64 * w;
    }
    for (sc, st) in exp_list {
        *rm3_weights.entry(st).or_insert(0.0) += 0.36 * (sc / exp_sum);
    }

    // Score corpus with RM3-expanded stem weights via BM25+
    let mut scores: BTreeMap<usize, f64> = BTreeMap::new();
    let k1 = 1.35;
    let b = 0.45;
    let delta = 0.35;
    for (st, w) in rm3_weights {
        let idf = subword_idx.stem_idf(&st);
        if let Some(plist) = subword_idx.stem_postings.get(&st) {
            for &(doc_id, tf) in plist {
                if !subword_idx.active[doc_id] {
                    continue;
                }
                let tff = f64::from(tf);
                let denom = tff
                    + k1 * (1.0 - b
                        + b * subword_idx.doc_stem_len[doc_id] / subword_idx.avg_stem_len);
                let bm = (tff * (k1 + 1.0)) / denom + delta;
                *scores.entry(doc_id).or_insert(0.0) += w * idf * bm;
            }
        }
    }

    let mut out: Vec<(usize, f32)> = scores.into_iter().map(|(id, s)| (id, s as f32)).collect();
    out.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(top_k);
    out
}
