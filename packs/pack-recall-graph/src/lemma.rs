use crate::temporal::doc_structural_features;
use crate::terms::{
    lemmatize_en, tokenize_content_positions, tokenize_lemmas, within_edit_distance_1,
};
use std::collections::{BTreeMap, BTreeSet};

/// Inverse document frequencies must use the same population after erasure as on first build.
fn idfs(df: &BTreeMap<String, usize>, n: usize) -> BTreeMap<String, f64> {
    let nf = n.max(1) as f64;
    df.iter()
        .filter(|&(_, &count)| count > 0)
        .map(|(term, &count)| {
            let d = count as f64;
            (
                term.clone(),
                ((nf - d + 0.5) / (d + 0.5) + 1.0).ln().max(0.01),
            )
        })
        .collect()
}

/// Lemma and morph-root postings plus ordered positions for tight windows.
pub struct LemmaSpanIndex {
    pub n_docs: usize,
    pub n_active: usize,
    pub lemma_postings: BTreeMap<String, Vec<(usize, u32)>>,
    pub lemma_df: BTreeMap<String, usize>,
    pub lemma_idf: BTreeMap<String, f64>,
    pub root_postings: BTreeMap<String, Vec<usize>>,
    pub root_df: BTreeMap<String, usize>,
    pub root_idf: BTreeMap<String, f64>,
    pub lemma_bigrams: BTreeMap<String, Vec<usize>>,
    pub vocab: Vec<String>,
    pub tri_to_vocab: BTreeMap<String, Vec<usize>>,
    pub doc_lemma_seqs: Vec<Vec<(String, String)>>,
    pub doc_unique_lemmas: Vec<Vec<String>>,
    pub doc_unique_roots: Vec<Vec<String>>,
    pub doc_lens: Vec<f64>,
    pub total_doc_len: f64,
    pub avg_doc_len: f64,
    pub active: Vec<bool>,
}

impl LemmaSpanIndex {
    pub fn build(texts: &[String]) -> Self {
        let n = texts.len();
        let mut lemma_postings: BTreeMap<String, Vec<(usize, u32)>> = BTreeMap::new();
        let mut root_postings: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut lemma_bigrams: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut doc_lemma_seqs: Vec<Vec<(String, String)>> = Vec::with_capacity(n);
        let mut doc_unique_lemmas: Vec<Vec<String>> = Vec::with_capacity(n);
        let mut doc_unique_roots: Vec<Vec<String>> = Vec::with_capacity(n);
        let mut doc_lens: Vec<f64> = Vec::with_capacity(n);

        for (doc_id, txt) in texts.iter().enumerate() {
            let seq = tokenize_content_positions(txt);
            doc_lens.push(seq.len().max(1) as f64);
            let mut tf: BTreeMap<&str, u32> = BTreeMap::new();
            let mut seen_roots: BTreeSet<&str> = BTreeSet::new();
            let mut u_roots: Vec<String> = Vec::new();
            for (lem, root) in &seq {
                *tf.entry(lem.as_str()).or_insert(0) += 1;
                if root != lem && root.len() >= 4 && seen_roots.insert(root.as_str()) {
                    root_postings.entry(root.clone()).or_default().push(doc_id);
                    u_roots.push(root.clone());
                }
            }
            let mut u_lems: Vec<String> = Vec::with_capacity(tf.len());
            for (lem, c) in tf {
                lemma_postings
                    .entry(lem.to_string())
                    .or_default()
                    .push((doc_id, c));
                u_lems.push(lem.to_string());
            }
            let mut seen_bi: BTreeSet<String> = BTreeSet::new();
            for win in seq.windows(2) {
                let bi = format!("{}\x1f{}", win[0].0, win[1].0);
                if seen_bi.insert(bi.clone()) {
                    lemma_bigrams.entry(bi).or_default().push(doc_id);
                }
            }
            doc_lemma_seqs.push(seq);
            doc_unique_lemmas.push(u_lems);
            doc_unique_roots.push(u_roots);
        }

        let total_doc_len = doc_lens.iter().sum::<f64>();
        let avg_doc_len = if n > 0 {
            total_doc_len / (n as f64)
        } else {
            1.0
        };
        let lemma_df: BTreeMap<String, usize> = lemma_postings
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect();
        let root_df: BTreeMap<String, usize> = root_postings
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect();
        let lemma_idf = idfs(&lemma_df, n);
        let root_idf = idfs(&root_df, n);
        let mut vocab: Vec<String> = lemma_postings.keys().cloned().collect();
        vocab.sort();
        let mut tri_to_vocab: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (vi, w) in vocab.iter().enumerate() {
            if w.is_ascii() && w.len() >= 4 {
                let b = w.as_bytes();
                let mut seen: BTreeSet<&[u8]> = BTreeSet::new();
                for win in b.windows(3) {
                    if seen.insert(win) {
                        if let Ok(s) = std::str::from_utf8(win) {
                            tri_to_vocab.entry(s.to_string()).or_default().push(vi);
                        }
                    }
                }
            }
        }

        Self {
            n_docs: n,
            n_active: n,
            lemma_postings,
            lemma_df,
            lemma_idf,
            root_postings,
            root_df,
            root_idf,
            lemma_bigrams,
            vocab,
            tri_to_vocab,
            doc_lemma_seqs,
            doc_unique_lemmas,
            doc_unique_roots,
            doc_lens,
            total_doc_len,
            avg_doc_len,
            active: vec![true; n],
        }
    }

    /// Exact unlearning (`erase_doc`): decrements active counts, `lemma_df`/`root_df`, and
    /// recomputes `avg_doc_len` + exact active-corpus `lemma_idf`/`root_idf` -> `< 1e-12` parity vs rebuild
    pub fn erase_doc(&mut self, doc_id: usize) {
        if doc_id >= self.active.len() || !self.active[doc_id] {
            return;
        }
        self.active[doc_id] = false;
        self.n_active = self.n_active.saturating_sub(1);
        self.total_doc_len = (self.total_doc_len - self.doc_lens[doc_id]).max(0.0);
        self.avg_doc_len = if self.n_active > 0 {
            (self.total_doc_len / (self.n_active as f64)).max(1.0)
        } else {
            1.0
        };
        for lem in &self.doc_unique_lemmas[doc_id] {
            if let Some(df) = self.lemma_df.get_mut(lem) {
                *df = df.saturating_sub(1);
            }
        }
        for root in &self.doc_unique_roots[doc_id] {
            if let Some(df) = self.root_df.get_mut(root) {
                *df = df.saturating_sub(1);
            }
        }
        self.doc_unique_lemmas[doc_id].clear();
        self.doc_unique_roots[doc_id].clear();
        self.doc_lemma_seqs[doc_id].clear();
        // Refresh exact BM25 IDF tables on active survivors (removing zero-df terms)
        self.lemma_idf = idfs(&self.lemma_df, self.n_active);
        self.root_idf = idfs(&self.root_df, self.n_active);
    }

    /// ARM: `recall_graph.arm.exact_lemma_fuzzy` — BM25+ over lemmas + morph-root fallback +
    /// Damerau-Levenshtein-1 typo repair + lemmatized bigrams + IDF query-coverage multiplier
    pub fn search_lemma_fuzzy(&self, question: &str, rows: usize) -> Vec<(usize, f32)> {
        let q_seq = tokenize_content_positions(question);
        if q_seq.is_empty() {
            return Vec::new();
        }
        // Salient proper names & numbers from raw query
        let mut salient: BTreeSet<String> = BTreeSet::new();
        let mut cur = String::new();
        let mut is_sal = false;
        for ch in question.chars() {
            if ch.is_alphanumeric() {
                if ch.is_uppercase() || ch.is_ascii_digit() {
                    is_sal = true;
                }
                cur.push(ch);
            } else {
                if is_sal && cur.len() >= 2 {
                    salient.insert(lemmatize_en(&cur.to_lowercase()));
                }
                cur.clear();
                is_sal = false;
            }
        }
        if is_sal && cur.len() >= 2 {
            salient.insert(lemmatize_en(&cur.to_lowercase()));
        }

        let k1 = 1.2_f64;
        let b = 0.62_f64;
        let mut scores: BTreeMap<usize, f64> = BTreeMap::new();
        let mut matched_idf: BTreeMap<usize, f64> = BTreeMap::new();
        let mut total_q_idf = 0.0;
        let mut resolved_lems: Vec<String> = Vec::with_capacity(q_seq.len());
        let mut seen_q: BTreeSet<&str> = BTreeSet::new();

        for (lem, root) in &q_seq {
            if !seen_q.insert(lem.as_str()) {
                resolved_lems.push(lem.clone());
                continue;
            }
            let sal_m = if salient.contains(lem) { 1.42 } else { 1.0 };
            if self.lemma_df.get(lem).copied().unwrap_or(0) > 0 {
                let list = &self.lemma_postings[lem];
                let idf_v = self.lemma_idf.get(lem).copied().unwrap_or(1.5) * sal_m;
                total_q_idf += idf_v;
                for &(doc_id, tf) in list {
                    if !self.active[doc_id] {
                        continue;
                    }
                    let tf_f = f64::from(tf);
                    let denom =
                        tf_f + k1 * (1.0 - b + b * (self.doc_lens[doc_id] / self.avg_doc_len));
                    let s = idf_v * (tf_f * (k1 + 1.0) / denom);
                    *scores.entry(doc_id).or_insert(0.0) += s;
                    *matched_idf.entry(doc_id).or_insert(0.0) += idf_v;
                }
                resolved_lems.push(lem.clone());
                // Also give gentle morphological-root credit to docs sharing the exact root (`competitor` <-> `competing`)
                if root != lem && root.len() >= 4 {
                    let rdf = self.root_df.get(root).copied().unwrap_or(0);
                    if rdf > 0 && rdf <= 350 {
                        if let Some(rdocs) = self.root_postings.get(root) {
                            let ridf = self.root_idf.get(root).copied().unwrap_or(2.0) * 0.42;
                            for &doc_id in rdocs {
                                if self.active[doc_id] {
                                    *scores.entry(doc_id).or_insert(0.0) += ridf;
                                }
                            }
                        }
                    }
                }
            } else {
                // First try morphological root fallback, then Damerau-Levenshtein-1 typo repair
                let mut found_fuzzy = false;
                if lem.is_ascii() && lem.len() >= 4 {
                    let tb = lem.as_bytes();
                    let mut cand_counts: BTreeMap<usize, u32> = BTreeMap::new();
                    for win in tb.windows(3) {
                        if let Ok(tri) = std::str::from_utf8(win) {
                            if let Some(vids) = self.tri_to_vocab.get(tri) {
                                for &vi in vids {
                                    if self.vocab[vi].len().abs_diff(lem.len()) <= 1 {
                                        *cand_counts.entry(vi).or_insert(0) += 1;
                                    }
                                }
                            }
                        }
                    }
                    let mut fuzzy: Vec<(&str, f64)> = cand_counts
                        .into_keys()
                        .filter_map(|vi| {
                            let w = self.vocab[vi].as_str();
                            if self.lemma_df.get(w).copied().unwrap_or(0) > 0
                                && within_edit_distance_1(lem, w)
                            {
                                Some((w, self.lemma_idf.get(w).copied().unwrap_or(2.0)))
                            } else {
                                None
                            }
                        })
                        .collect();
                    fuzzy.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
                    fuzzy.truncate(3);
                    if let Some(&(best_w, best_idf)) = fuzzy.first() {
                        found_fuzzy = true;
                        resolved_lems.push(best_w.to_string());
                        let eff_idf = 0.88 * best_idf * sal_m;
                        total_q_idf += eff_idf;
                        let mut doc_best: BTreeMap<usize, f64> = BTreeMap::new();
                        for (rm, &(mw, midf)) in fuzzy.iter().enumerate() {
                            let wm = if rm == 0 { 0.90 } else { 0.55 };
                            if let Some(list) = self.lemma_postings.get(mw) {
                                for &(doc_id, tf) in list {
                                    if !self.active[doc_id] {
                                        continue;
                                    }
                                    let tf_f = f64::from(tf);
                                    let denom = tf_f
                                        + k1 * (1.0 - b
                                            + b * (self.doc_lens[doc_id] / self.avg_doc_len));
                                    let s = wm * midf * sal_m * (tf_f * (k1 + 1.0) / denom);
                                    let e = doc_best.entry(doc_id).or_insert(0.0);
                                    if s > *e {
                                        *e = s;
                                    }
                                }
                            }
                        }
                        for (doc_id, s) in doc_best {
                            *scores.entry(doc_id).or_insert(0.0) += s;
                            *matched_idf.entry(doc_id).or_insert(0.0) += eff_idf;
                        }
                    }
                }
                if !found_fuzzy && root.len() >= 4 {
                    let rdf = self.root_df.get(root).copied().unwrap_or(0);
                    if rdf > 0 && rdf <= 350 {
                        if let Some(rdocs) = self.root_postings.get(root) {
                            let ridf =
                                self.root_idf.get(root).copied().unwrap_or(2.2) * 0.72 * sal_m;
                            total_q_idf += ridf;
                            for &doc_id in rdocs {
                                if self.active[doc_id] {
                                    *scores.entry(doc_id).or_insert(0.0) += ridf;
                                    *matched_idf.entry(doc_id).or_insert(0.0) += ridf;
                                }
                            }
                        }
                    }
                    resolved_lems.push(lem.clone());
                } else if !found_fuzzy {
                    resolved_lems.push(lem.clone());
                }
            }
        }

        // Lemmatized bigram bonus
        for win in resolved_lems.windows(2) {
            let bi = format!("{}\x1f{}", win[0], win[1]);
            if let Some(list) = self.lemma_bigrams.get(&bi) {
                let idf_bi = (self.lemma_idf.get(&win[0]).copied().unwrap_or(2.0)
                    + self.lemma_idf.get(&win[1]).copied().unwrap_or(2.0))
                    * 0.48;
                for &doc_id in list {
                    if self.active[doc_id] {
                        *scores.entry(doc_id).or_insert(0.0) += idf_bi;
                    }
                }
            }
        }

        if total_q_idf > 1e-6 {
            for (doc_id, sc) in &mut scores {
                let cov = matched_idf.get(doc_id).copied().unwrap_or(0.0) / total_q_idf;
                *sc *= 1.0 + 0.72 * cov;
            }
        }

        let mut ranked: Vec<(usize, f32)> = scores
            .into_iter()
            .filter(|&(_, s)| s > 0.0)
            .map(|(k, s)| (k, s as f32))
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(rows);
        ranked
    }

    /// ARM: `recall_graph.arm.span_proximity` — Tight-Window Query-Term Span Proximity & Ordered Density
    /// Reranks a shortlist of candidates (or top lemma hits) by how tightly all matched query concepts
    /// cluster inside a single contiguous sentence/phrase window (`span <= 20` content tokens).
    pub fn search_span_proximity(
        &self,
        question: &str,
        candidate_pool: &[usize],
        rows: usize,
    ) -> Vec<(usize, f32)> {
        let q_seq = tokenize_content_positions(question);
        if q_seq.is_empty() {
            return Vec::new();
        }
        // Build unique query lemma + root target list with IDF weights
        let mut q_targets: Vec<(String, String, f64)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (lem, root) in q_seq {
            if seen.insert(lem.clone()) {
                let idf = self.lemma_idf.get(&lem).copied().unwrap_or(3.5);
                q_targets.push((lem, root, idf));
            }
        }
        let total_idf: f64 = q_targets.iter().map(|x| x.2).sum::<f64>().max(1e-6);

        let mut out: Vec<(usize, f32)> = Vec::with_capacity(candidate_pool.len());
        for &doc_id in candidate_pool {
            if doc_id >= self.n_docs || !self.active[doc_id] {
                continue;
            }
            let dseq = &self.doc_lemma_seqs[doc_id];
            if dseq.is_empty() {
                continue;
            }
            // Collect positions of each matched query target (exact lemma = 1.0, morph root = 0.65)
            let mut hits: Vec<(usize, usize, f64)> = Vec::new(); // (pos, q_idx, strength)
            for (pos, (dl, dr)) in dseq.iter().enumerate() {
                for (qi, (ql, qr, qidf)) in q_targets.iter().enumerate() {
                    if dl == ql {
                        hits.push((pos, qi, *qidf));
                    } else if qr.len() >= 4 && dr == qr {
                        hits.push((pos, qi, 0.62 * qidf));
                    }
                }
            }
            if hits.is_empty() {
                continue;
            }
            // Find the single highest-IDF-density compact window of width <= 18 content tokens
            let mut best_win_score = 0.0_f64;
            let mut best_ordered_pairs = 0.0_f64;
            let mut global_matched = vec![0.0_f64; q_targets.len()];
            for &(_, qi, st) in &hits {
                if st > global_matched[qi] {
                    global_matched[qi] = st;
                }
            }
            let global_cov = global_matched.iter().sum::<f64>() / total_idf;

            for i in 0..hits.len() {
                let start_pos = hits[i].0;
                let mut local_best = vec![0.0_f64; q_targets.len()];
                let mut last_pos = start_pos;
                let mut ord_pairs = 0.0_f64;
                let mut prev_qi = hits[i].1;
                for j in i..hits.len() {
                    if hits[j].0 - start_pos > 18 {
                        break;
                    }
                    let qi = hits[j].1;
                    if hits[j].2 > local_best[qi] {
                        local_best[qi] = hits[j].2;
                    }
                    if j > i && qi == prev_qi + 1 && hits[j].0 <= last_pos + 3 {
                        ord_pairs += 1.0;
                    }
                    prev_qi = qi;
                    last_pos = hits[j].0;
                }
                let local_sum: f64 = local_best.iter().sum();
                let n_distinct = local_best.iter().filter(|&&v| v > 0.0).count();
                let span = (last_pos - start_pos + 1) as f64;
                // Tightness bonus: all terms packed into span ~ n_distinct
                let tightness = if n_distinct >= 2 {
                    ((n_distinct as f64) / span).sqrt()
                } else {
                    0.35
                };
                let wscore = (local_sum / total_idf) * (0.55 + 0.45 * tightness) + 0.14 * ord_pairs;
                if wscore > best_win_score {
                    best_win_score = wscore;
                    best_ordered_pairs = ord_pairs;
                }
            }
            let final_s = 0.65 * best_win_score + 0.35 * global_cov + 0.05 * best_ordered_pairs;
            if final_s > 0.0 {
                out.push((doc_id, final_s as f32));
            }
        }
        out.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.truncate(rows);
        out
    }
}

/// First-class Oneiron `conduct` / standing-directive / user-preference matcher
/// Identifies standing rules (`"Always ..."`, `"Never ..."`, `"I prefer ..."`, `"when I ask ..."`)
/// and matches them to queries via BOTH lexical/physics overlap AND general intent-domain classes
/// (date/timeline formatting, structure/design/style, scheduling/pacing, recommendation/preferences).
pub fn run_directive_rule_arm(
    question: &str,
    texts: &[String],
    active: &[bool],
    lemma_idx: &LemmaSpanIndex,
    rows: usize,
) -> Vec<(usize, f32)> {
    let ql = question.to_lowercase();
    let q_lems: BTreeSet<String> = tokenize_lemmas(question).into_iter().collect();

    // General memory-vault intent categories (domain-agnostic!)
    let q_date_time = ql.starts_with("when ")
        || ql.contains("date")
        || ql.contains("timeline")
        || ql.contains("deadline")
        || ql.contains("month")
        || ql.contains("year");
    let q_format_design = ql.contains("format")
        || ql.contains("organize")
        || ql.contains("structure")
        || ql.contains("design")
        || ql.contains("desing")
        || ql.contains("style")
        || ql.contains("layout")
        || ql.contains("template");
    let q_schedule_work = ql.contains("schedule")
        || ql.contains("session")
        || ql.contains("break up")
        || ql.contains("breaking up")
        || ql.contains("pace")
        || ql.contains("plan");
    let q_suggest_pref = ql.contains("suggest")
        || ql.contains("recommend")
        || ql.contains("how should")
        || ql.contains("what type")
        || ql.contains("add")
        || ql.contains("include")
        || ql.contains("prefer");

    let mut out: Vec<(usize, f32)> = Vec::new();
    for (doc_id, txt) in texts.iter().enumerate() {
        if doc_id >= active.len() || !active[doc_id] {
            continue;
        }
        let sf = doc_structural_features(txt, doc_id, texts.len());
        let is_dir = sf[2] > 0.5;
        let is_pref = sf[3] > 0.5;
        if !is_dir && !is_pref {
            continue;
        }
        let tl = txt.to_lowercase();
        let mut score = 0.0_f64;

        // 1. Direct lemmatized IDF overlap between question and standing rule/preference
        let mut overlap_idf = 0.0;
        let mut seen_d: BTreeSet<&str> = BTreeSet::new();
        for (dl, _) in &lemma_idx.doc_lemma_seqs[doc_id] {
            if q_lems.contains(dl) && seen_d.insert(dl.as_str()) {
                overlap_idf += lemma_idx.lemma_idf.get(dl).copied().unwrap_or(2.0);
            }
        }
        score += 0.45 * overlap_idf;

        // 2. General standing-directive trigger match (e.g., "Always format dates ... when I ask about timeline")
        if is_dir {
            if q_date_time
                && (tl.contains("date") || tl.contains("timeline") || tl.contains("month"))
            {
                score += 2.6;
            }
            if q_format_design
                && (tl.contains("format")
                    || tl.contains("bullet")
                    || tl.contains("minimalist")
                    || tl.contains("heading")
                    || tl.contains("design")
                    || tl.contains("style")
                    || tl.contains("structur"))
            {
                score += 2.2;
            }
            if q_schedule_work
                && (tl.contains("schedule") || tl.contains("session") || tl.contains("time"))
            {
                score += 1.8;
            }
            // Concise standing instructions beat long prose
            if sf[0] > 0.5 {
                score += 0.35;
            }
        }

        // 3. Preference trigger match ("I prefer ..." when user asks for suggestions/formatting/scheduling)
        if is_pref && (q_suggest_pref || q_format_design || q_schedule_work) {
            score += 0.95 + 0.35 * overlap_idf;
            if q_schedule_work
                && (tl.contains("burst")
                    || tl.contains("minute")
                    || tl.contains("session")
                    || tl.contains("pace"))
            {
                score += 1.4;
            }
            if q_format_design
                && (tl.contains("style") || tl.contains("standard") || tl.contains("format"))
            {
                score += 1.2;
            }
        }

        if score > 0.60 {
            out.push((doc_id, score as f32));
        }
    }
    out.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(rows);
    out
}
