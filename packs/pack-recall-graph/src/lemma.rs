use crate::temporal::{SHORT_USER_CHARS, directive_flags};
use crate::terms::{
    lemmatize_en, phrase_matcher, tokenize_content_positions, tokenize_lemmas,
    within_edit_distance_1,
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

fn trigrams(word: &str) -> impl Iterator<Item = &str> {
    word.char_indices()
        .zip(word.char_indices().skip(2))
        .map(move |((start, _), (end, ch))| &word[start..end + ch.len_utf8()])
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
            if w.chars().count() >= 4 {
                let mut seen = BTreeSet::new();
                for tri in trigrams(w) {
                    if seen.insert(tri) {
                        tri_to_vocab.entry(tri.to_string()).or_default().push(vi);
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

    /// Remove one row and recompute IDF and average length over the surviving documents.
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
        self.lemma_idf = idfs(&self.lemma_df, self.n_active);
        self.root_idf = idfs(&self.root_df, self.n_active);
    }

    fn corrections(&self, lemma: &str) -> Vec<(&str, f64)> {
        if lemma.chars().nth(3).is_none() {
            return Vec::new();
        }
        let mut candidates = BTreeSet::new();
        for ids in trigrams(lemma).filter_map(|tri| self.tri_to_vocab.get(tri)) {
            candidates.extend(ids.iter().copied());
        }
        let mut matches: Vec<_> = candidates
            .into_iter()
            .map(|id| self.vocab[id].as_str())
            .filter(|&word| {
                self.lemma_df.get(word).copied().unwrap_or(0) > 0
                    && within_edit_distance_1(lemma, word)
            })
            .map(|word| (word, self.lemma_idf.get(word).copied().unwrap_or(2.0)))
            .collect();
        matches.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        matches.truncate(3);
        matches
    }

    fn term_weights<'a>(
        &'a self,
        postings: &'a [(usize, u32)],
    ) -> impl Iterator<Item = (usize, f64)> + 'a {
        let k1 = 1.2_f64;
        let b = 0.62_f64;
        postings
            .iter()
            .filter(|&&(id, _)| self.active[id])
            .map(move |&(id, tf)| {
                let tf = f64::from(tf);
                let denom = tf + k1 * (1.0 - b + b * (self.doc_lens[id] / self.avg_doc_len));
                (id, tf * (k1 + 1.0) / denom)
            })
    }

    /// Score lemmas with BM25+, falling back to morphological roots and single-edit corrections.
    pub fn search_lemma_fuzzy(&self, question: &str, rows: usize) -> Vec<(usize, f32)> {
        let q_seq = tokenize_content_positions(question);
        if q_seq.is_empty() {
            return Vec::new();
        }
        let mut salient = BTreeSet::new();
        for word in question.split(|ch: char| !ch.is_alphanumeric()) {
            if word.len() >= 2
                && word
                    .chars()
                    .any(|ch| ch.is_uppercase() || ch.is_ascii_digit())
            {
                salient.insert(lemmatize_en(&word.to_lowercase()));
            }
        }

        let mut scores = BTreeMap::<usize, (f64, f64)>::new();
        let mut add = |id, score, matched_idf| {
            let (sum, matched) = scores.entry(id).or_default();
            *sum += score;
            *matched += matched_idf;
        };
        let mut total_q_idf = 0.0;
        let mut resolved_lems: Vec<&str> = Vec::with_capacity(q_seq.len());
        let mut seen_q = BTreeSet::new();
        for (idx, (lem, root)) in q_seq.iter().enumerate() {
            resolved_lems.push(lem);
            if !seen_q.insert(lem.as_str()) {
                continue;
            }
            let salience = if salient.contains(lem) { 1.42 } else { 1.0 };
            let exact = self.lemma_df.get(lem).copied().unwrap_or(0) > 0;
            if exact {
                let idf = self.lemma_idf.get(lem).copied().unwrap_or(1.5) * salience;
                total_q_idf += idf;
                for (id, weight) in self.term_weights(&self.lemma_postings[lem]) {
                    add(id, idf * weight, idf);
                }
            } else {
                let corrections = self.corrections(lem);
                if let Some(&(best, best_idf)) = corrections.first() {
                    resolved_lems[idx] = best;
                    let idf = 0.88 * best_idf * salience;
                    total_q_idf += idf;
                    let mut doc_best = BTreeMap::<usize, f64>::new();
                    for (rank, (word, word_idf)) in corrections.into_iter().enumerate() {
                        let Some(list) = self.lemma_postings.get(word) else {
                            continue;
                        };
                        let discount = if rank == 0 { 0.90 } else { 0.55 };
                        for (id, weight) in self.term_weights(list) {
                            let score = discount * word_idf * salience * weight;
                            let current = doc_best.entry(id).or_default();
                            if score > *current {
                                *current = score;
                            }
                        }
                    }
                    for (id, score) in doc_best {
                        add(id, score, idf);
                    }
                    continue;
                }
            }

            if root.len() < 4
                || (exact && root == lem)
                || !matches!(self.root_df.get(root), Some(1..=350))
            {
                continue;
            }
            let Some(docs) = self.root_postings.get(root) else {
                continue;
            };
            let idf = self.root_idf.get(root).copied();
            // A root supplements an exact match but earns coverage only as a fallback.
            let bonus = if exact {
                idf.unwrap_or(2.0) * 0.42
            } else {
                idf.unwrap_or(2.2) * 0.72 * salience
            };
            let matched = if exact { 0.0 } else { bonus };
            total_q_idf += matched;
            for &id in docs {
                if self.active[id] {
                    add(id, bonus, matched);
                }
            }
        }

        for win in resolved_lems.windows(2) {
            let bi = format!("{}\x1f{}", win[0], win[1]);
            if let Some(list) = self.lemma_bigrams.get(&bi) {
                let idf_bi = (self.lemma_idf.get(win[0]).copied().unwrap_or(2.0)
                    + self.lemma_idf.get(win[1]).copied().unwrap_or(2.0))
                    * 0.48;
                for &doc_id in list {
                    if self.active[doc_id] {
                        add(doc_id, idf_bi, 0.0);
                    }
                }
            }
        }

        let mut ranked: Vec<_> = scores
            .into_iter()
            .filter_map(|(id, (mut score, matched))| {
                if total_q_idf > 1e-6 {
                    score *= 1.0 + 0.72 * (matched / total_q_idf);
                }
                (score > 0.0).then_some((id, score as f32))
            })
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(rows);
        ranked
    }

    /// Rerank candidates by the density and order of matched terms in a short span. A span can
    /// extend up to 18 content-token positions beyond its first match.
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
                let mut distinct_positions = 1;
                let mut ord_pairs = 0.0_f64;
                let mut prev_qi = hits[i].1;
                for &(pos, qi, strength) in &hits[i..] {
                    if pos - start_pos > 18 {
                        break;
                    }
                    local_best[qi] = local_best[qi].max(strength);
                    if pos > last_pos {
                        distinct_positions += 1;
                        if qi == prev_qi + 1 && pos <= last_pos + 3 {
                            ord_pairs += 1.0;
                        }
                    }
                    prev_qi = qi;
                    last_pos = pos;
                }
                let local_sum: f64 = local_best.iter().sum();
                let n_distinct = local_best.iter().filter(|&&v| v > 0.0).count();
                let span = (last_pos - start_pos + 1) as f64;
                // A token may cover several related targets but only one slot in the span.
                let tightness = if n_distinct >= 2 && distinct_positions >= 2 {
                    (distinct_positions as f64 / span).min(1.0).sqrt()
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

/// Rank standing instructions and preferences by lexical overlap and the kind of request they
/// govern, such as formatting or scheduling.
pub fn run_directive_rule_arm(
    question: &str,
    texts: &[String],
    active: &[bool],
    lemma_idx: &LemmaSpanIndex,
    rows: usize,
) -> Vec<(usize, f32)> {
    let ql = question.to_lowercase();
    let asks = phrase_matcher(&ql);
    let q_lems: BTreeSet<String> = tokenize_lemmas(question).into_iter().collect();

    let q_date_time =
        ql.starts_with("when ") || asks(&["date", "timeline", "deadline", "month", "year"]);
    let q_format_design = asks(&[
        "format",
        "organize",
        "structure",
        "design",
        "desing",
        "style",
        "layout",
        "template",
    ]);
    let q_schedule_work = asks(&[
        "schedule",
        "session",
        "break up",
        "breaking up",
        "pace",
        "plan",
    ]);
    let q_suggest_pref = asks(&[
        "suggest",
        "recommend",
        "how should",
        "what type",
        "add",
        "include",
        "prefer",
    ]);

    let mut out: Vec<(usize, f32)> = Vec::new();
    for (doc_id, txt) in texts.iter().enumerate() {
        if doc_id >= active.len() || !active[doc_id] {
            continue;
        }
        let tl = txt.to_lowercase();
        let mentions = phrase_matcher(&tl);
        let (is_dir, is_pref) = directive_flags(&tl);
        if !is_dir && !is_pref {
            continue;
        }

        let mut overlap_idf = 0.0;
        let mut seen_d: BTreeSet<&str> = BTreeSet::new();
        for (dl, _) in &lemma_idx.doc_lemma_seqs[doc_id] {
            if q_lems.contains(dl) && seen_d.insert(dl.as_str()) {
                overlap_idf += lemma_idx.lemma_idf.get(dl).copied().unwrap_or(2.0);
            }
        }
        let mut score = 0.45 * overlap_idf;

        if is_dir {
            if q_date_time && mentions(&["date", "timeline", "month"]) {
                score += 2.6;
            }
            if q_format_design
                && mentions(&[
                    "format",
                    "bullet",
                    "minimalist",
                    "heading",
                    "design",
                    "style",
                    "structur",
                ])
            {
                score += 2.2;
            }
            if q_schedule_work && mentions(&["schedule", "session", "time"]) {
                score += 1.8;
            }
            if txt.chars().nth(SHORT_USER_CHARS).is_none() {
                score += 0.35;
            }
        }

        if is_pref && (q_suggest_pref || q_format_design || q_schedule_work) {
            score += 0.95 + 0.35 * overlap_idf;
            if q_schedule_work && mentions(&["burst", "minute", "session", "pace"]) {
                score += 1.4;
            }
            if q_format_design && mentions(&["style", "standard", "format"]) {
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
