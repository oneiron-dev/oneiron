use crate::terms::{
    morph_root, stem_en_deep, tokenize_content_raw, tokenize_lemmas, within_edit_distance_1,
};
use crate::{LemmaSpanIndex, SubwordMorphIndex};
use std::collections::{BTreeMap, BTreeSet};

/// Divergence-From-Randomness (`I(n)B2`) + Super-Linear `IDF^1.85` Rare-Head Anchor &
/// Ordered/Unordered Lemma Bigram BM25+
/// Solves the generic-query-frame trap (`"How should I choose a creator monitor?"` -> `"monitor"`
/// dominates `"choose"` + `"creator"` via `IDF^1.85` + top-1/top-2 rarest-concept anchor check!).
pub struct DfrRareAnchorIndex {
    pub n_docs: usize,
    pub n_active: usize,
    pub active: Vec<bool>,
    pub bigram_postings: BTreeMap<String, Vec<(usize, u32)>>,
    pub bigram_df: BTreeMap<String, usize>,
    pub doc_bigrams: Vec<Vec<String>>,
    pub doc_len: Vec<f64>,
    pub total_dl: f64,
    pub avg_dl: f64,
}

impl DfrRareAnchorIndex {
    pub fn build(texts: &[String], lemma_idx: &LemmaSpanIndex) -> Self {
        let n_docs = texts.len();
        let mut bigram_postings: BTreeMap<String, Vec<(usize, u32)>> = BTreeMap::new();
        let mut doc_bigrams: Vec<Vec<String>> = Vec::with_capacity(n_docs);
        let mut doc_len = Vec::with_capacity(n_docs);

        for (doc_id, seq) in lemma_idx.doc_lemma_seqs.iter().enumerate() {
            doc_len.push((seq.len().max(1)) as f64);
            let mut bi_tf: BTreeMap<String, u32> = BTreeMap::new();
            for win in seq.windows(2) {
                // Ordered adjacent bigram
                let ord_key = format!("{}>{}", win[0].0, win[1].0);
                *bi_tf.entry(ord_key).or_insert(0) += 1;
                // Unordered pair (canonical order)
                let uo_key = if win[0].0 <= win[1].0 {
                    format!("{}~{}", win[0].0, win[1].0)
                } else {
                    format!("{}~{}", win[1].0, win[0].0)
                };
                *bi_tf.entry(uo_key).or_insert(0) += 1;
            }
            let mut bi_keys: Vec<String> = Vec::with_capacity(bi_tf.len());
            for (k, c) in bi_tf {
                bigram_postings
                    .entry(k.clone())
                    .or_default()
                    .push((doc_id, c));
                bi_keys.push(k);
            }
            doc_bigrams.push(bi_keys);
        }
        let bigram_df: BTreeMap<String, usize> = bigram_postings
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect();
        let total_dl = doc_len.iter().sum::<f64>();
        let avg_dl = (total_dl / (n_docs.max(1) as f64)).max(1.0);
        Self {
            n_docs,
            n_active: n_docs,
            active: vec![true; n_docs],
            bigram_postings,
            bigram_df,
            doc_bigrams,
            doc_len,
            total_dl,
            avg_dl,
        }
    }

    pub fn erase_doc(&mut self, doc_id: usize) {
        if doc_id < self.n_docs && self.active[doc_id] {
            self.active[doc_id] = false;
            self.n_active = self.n_active.saturating_sub(1);
            self.total_dl = (self.total_dl - self.doc_len[doc_id]).max(0.0);
            self.avg_dl = if self.n_active > 0 {
                (self.total_dl / (self.n_active as f64)).max(1.0)
            } else {
                1.0
            };
            for bi in &self.doc_bigrams[doc_id] {
                if let Some(df) = self.bigram_df.get_mut(bi) {
                    *df = df.saturating_sub(1);
                }
            }
            self.doc_bigrams[doc_id].clear();
        }
    }

    /// Runs DFR `I(n)B2` + `IDF^1.85` Rare-Head Anchor + Bigram phrase scoring.
    /// Also returns per-doc rare-anchor diagnostics `(rare1_hit, rare2_hit, rare_idf_cov, bigram_idf)`
    /// for every scored document
    pub fn search_with_signals(
        &self,
        query: &str,
        lemma_idx: &LemmaSpanIndex,
        subword_idx: &SubwordMorphIndex,
        top_k: usize,
    ) -> (Vec<(usize, f32)>, BTreeMap<usize, [f64; 4]>) {
        let q_lems = tokenize_lemmas(query);
        let q_raw = tokenize_content_raw(query);
        if q_lems.is_empty() || self.n_active == 0 {
            return (Vec::new(), BTreeMap::new());
        }

        // Deduplicate query concepts and rank strictly by IDF descending to identify Rare Head Nouns
        let mut uniq_q: Vec<(f64, String, String)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (idx, l) in q_lems.iter().enumerate() {
            if seen.insert(l.clone()) {
                let st = if idx < q_raw.len() {
                    stem_en_deep(&q_raw[idx])
                } else {
                    stem_en_deep(l)
                };
                let idf_l = lemma_idx.lemma_idf.get(l).copied().unwrap_or(5.5);
                let idf_s = subword_idx.stem_idf(&st);
                let eff_idf = 0.65 * idf_l + 0.35 * idf_s;
                uniq_q.push((eff_idf, l.clone(), st));
            }
        }
        uniq_q.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

        let nf = self.n_active.max(1) as f64;
        let mut scores: BTreeMap<usize, f64> = BTreeMap::new();
        let mut rare1_hit: BTreeMap<usize, f64> = BTreeMap::new();
        let mut rare2_hit: BTreeMap<usize, f64> = BTreeMap::new();
        let mut matched_idf_sq: BTreeMap<usize, f64> = BTreeMap::new();
        let mut bigram_acc: BTreeMap<usize, f64> = BTreeMap::new();
        let mut total_idf_sq = 0.0_f64;

        for (q_rank, (eff_idf, lem, st)) in uniq_q.iter().enumerate() {
            let idf_sq = eff_idf.powf(1.85);
            total_idf_sq += idf_sq;

            // Collect all active docs matching this concept (exact lemma > deep stem > morph root)
            let mut doc_match: BTreeMap<usize, (f64, u32)> = BTreeMap::new();
            if let Some(plist) = lemma_idx.lemma_postings.get(lem) {
                for &(doc_id, tf) in plist {
                    if self.active[doc_id] && lemma_idx.active[doc_id] {
                        doc_match.insert(doc_id, (1.0, tf));
                    }
                }
            }
            if let Some(plist) = subword_idx.stem_postings.get(st) {
                for &(doc_id, tf) in plist {
                    if self.active[doc_id] && subword_idx.active[doc_id] {
                        doc_match
                            .entry(doc_id)
                            .and_modify(|e| {
                                if e.0 < 0.88 {
                                    *e = (0.88, tf);
                                }
                            })
                            .or_insert((0.88, tf));
                    }
                }
            }
            let rt = morph_root(lem);
            if rt.len() >= 4 {
                if let Some(plist) = lemma_idx.root_postings.get(&rt) {
                    for &doc_id in plist {
                        if self.active[doc_id] && lemma_idx.active[doc_id] {
                            doc_match.entry(doc_id).or_insert((0.72, 1));
                        }
                    }
                }
            }
            // Edit-1 fallback if zero exact/stem matches (typo rescue on rare anchor!)
            if doc_match.is_empty() && lem.len() >= 5 {
                for (cand_l, plist) in &lemma_idx.lemma_postings {
                    if cand_l.len().abs_diff(lem.len()) <= 1 && within_edit_distance_1(lem, cand_l)
                    {
                        for &(doc_id, tf) in plist {
                            if self.active[doc_id] && lemma_idx.active[doc_id] {
                                doc_match.entry(doc_id).or_insert((0.75, tf));
                            }
                        }
                    }
                }
            }

            let df = (doc_match.len().max(1)) as f64;
            // DFR I(n)B2 information content: log2((N + 1) / (df + 0.5))
            let dfr_info = ((nf + 1.0) / (df + 0.5)).log2().max(0.1);
            for (doc_id, (qual, tf)) in doc_match {
                let tfn =
                    f64::from(tf) * (1.0 + self.avg_dl / self.doc_len[doc_id].max(1.0)).log2();
                // DFR I(n)B2 Bernoulli after-effect normalization
                let gain = qual
                    * (tfn / (tfn + 1.0))
                    * dfr_info
                    * (0.55 + 0.45 * idf_sq / (eff_idf.max(0.5)));
                *scores.entry(doc_id).or_insert(0.0) += gain;
                *matched_idf_sq.entry(doc_id).or_insert(0.0) += qual * idf_sq;
                if q_rank == 0 {
                    let cur = rare1_hit.entry(doc_id).or_insert(0.0);
                    if qual > *cur {
                        *cur = qual;
                    }
                } else if q_rank == 1 {
                    let cur = rare2_hit.entry(doc_id).or_insert(0.0);
                    if qual > *cur {
                        *cur = qual;
                    }
                }
            }
        }

        // Adjacent lemma bigrams (ordered + unordered), weighted by constituent IDF geometric mean
        // so two common frame words ("choose creator") NEVER outscore a rare head noun ("monitor")
        let mut max_bi_idf = 0.0_f64;
        for win in q_lems.windows(2) {
            let idf_a = lemma_idx.lemma_idf.get(&win[0]).copied().unwrap_or(3.0);
            let idf_b = lemma_idx.lemma_idf.get(&win[1]).copied().unwrap_or(3.0);
            let pair_w = (idf_a * idf_b).sqrt();
            max_bi_idf += pair_w;
            let ord_key = format!("{}>{}", win[0], win[1]);
            if let Some(plist) = self.bigram_postings.get(&ord_key) {
                let sc_base = 0.28 * pair_w * pair_w / (idf_a.max(idf_b).max(1.0));
                for &(doc_id, tf) in plist {
                    if !self.active[doc_id] {
                        continue;
                    }
                    let sc = sc_base * (1.0 + f64::from(tf).ln());
                    *scores.entry(doc_id).or_insert(0.0) += sc;
                    *bigram_acc.entry(doc_id).or_insert(0.0) += pair_w;
                }
            }
            let uo_key = if win[0] <= win[1] {
                format!("{}~{}", win[0], win[1])
            } else {
                format!("{}~{}", win[1], win[0])
            };
            if let Some(plist) = self.bigram_postings.get(&uo_key) {
                let sc_base = 0.12 * pair_w * pair_w / (idf_a.max(idf_b).max(1.0));
                for &(doc_id, tf) in plist {
                    if !self.active[doc_id] {
                        continue;
                    }
                    let sc = sc_base * (1.0 + f64::from(tf).ln());
                    *scores.entry(doc_id).or_insert(0.0) += sc;
                    *bigram_acc.entry(doc_id).or_insert(0.0) += 0.5 * pair_w;
                }
            }
        }

        let inv_tot = 1.0 / total_idf_sq.max(1e-6);
        let inv_bi = 1.0 / max_bi_idf.max(1e-6);
        let mut signals: BTreeMap<usize, [f64; 4]> = BTreeMap::new();
        let mut out: Vec<(usize, f32)> = Vec::with_capacity(scores.len());
        for (doc_id, base_sc) in scores {
            let r1 = rare1_hit.get(&doc_id).copied().unwrap_or(0.0);
            let r2 = rare2_hit.get(&doc_id).copied().unwrap_or(0.0);
            let cov = (matched_idf_sq.get(&doc_id).copied().unwrap_or(0.0) * inv_tot).min(1.0);
            let bi = (bigram_acc.get(&doc_id).copied().unwrap_or(0.0) * inv_bi).min(1.5);
            // Rare-head multiplicative boost: hitting the #1 rarest concept lifts cleanly above frame-word decoys
            let boosted = base_sc * (0.62 + 0.34 * cov + 0.36 * r1 + 0.14 * r2);
            signals.insert(doc_id, [r1, r2, cov, bi]);
            out.push((doc_id, boosted as f32));
        }
        out.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.truncate(top_k);
        (out, signals)
    }
}
