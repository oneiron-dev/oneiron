//! Viewer-local four-layer diffusion and one-hop reranking.
use crate::corpus::{Check, Hits, Work};
use crate::embedding::{PhysicsEmbedder, dot_f64};
use crate::temporal::{chronology, millis};
use crate::terms::tokenize_words;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemporalPolarity {
    Backward,       // "before", "earliest", "first", "originally", "initially"
    Forward,        // "after", "latest", "now", "updated", "changed", "currently", "contradiction"
    TimelineSpread, // "order", "sequence", "timeline", "progression", "chronological", "evolution"
    Neutral,
}

fn contains_prefix(haystack: &str, prefix: &str) -> bool {
    let bytes = haystack.as_bytes();
    haystack
        .match_indices(prefix)
        .any(|(start, _)| start == 0 || !bytes[start - 1].is_ascii_alphanumeric())
}

fn contains_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    haystack.match_indices(word).any(|(start, matched)| {
        let end = start + matched.len();
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        left_ok && right_ok
    })
}

pub fn detect_temporal_polarity(question: &str) -> TemporalPolarity {
    let ql = question.to_lowercase();
    let has_timeline = contains_prefix(&ql, "chronolog")
        || contains_word(&ql, "order of")
        || contains_word(&ql, "sequence of")
        || contains_prefix(&ql, "timeline")
        || contains_prefix(&ql, "progression")
        || contains_word(&ql, "from earliest")
        || contains_word(&ql, "step by step")
        || contains_prefix(&ql, "evolve")
        || contains_word(&ql, "over time");
    if has_timeline {
        return TemporalPolarity::TimelineSpread;
    }
    let has_back = contains_word(&ql, "first")
        || contains_prefix(&ql, "earliest")
        || contains_prefix(&ql, "initial")
        || contains_prefix(&ql, "original")
        || contains_word(&ql, "before")
        || contains_word(&ql, "began")
        || contains_word(&ql, "started");
    let has_fwd = contains_word(&ql, "latest")
        || contains_word(&ql, "most recent")
        || contains_prefix(&ql, "currently")
        || contains_word(&ql, "now")
        || contains_word(&ql, "updated")
        || contains_word(&ql, "changed")
        || contains_word(&ql, "instead")
        || contains_prefix(&ql, "contradict")
        || contains_word(&ql, "replaced")
        || contains_word(&ql, "after")
        || contains_word(&ql, "final");
    match (has_back, has_fwd) {
        (true, true) => TemporalPolarity::TimelineSpread,
        (true, false) => TemporalPolarity::Backward,
        (false, true) => TemporalPolarity::Forward,
        (false, false) => TemporalPolarity::Neutral,
    }
}

type Edges = [BTreeMap<usize, (f64, u8)>];

fn insert_edge(edges: &mut Edges, u: usize, v: usize, w: f64, kind: u8) {
    if u != v && w > 1e-9 {
        let e = edges[u].entry(v).or_default();
        e.0 += w;
        e.1 |= kind;
    }
}

// Both lexical layers first accumulate pair weights in term order, then
// normalize and cap each outgoing neighborhood independently.
fn bridges(
    edges: &mut Edges,
    postings: &BTreeMap<String, Vec<usize>>,
    idf: Option<&BTreeMap<String, f64>>,
) {
    let (max_df, degree, scale, mask) = if idf.is_some() {
        (if edges.len() <= 2048 { 14 } else { 18 }, 10, 0.85, 1)
    } else {
        (10, 6, 0.70, 8)
    };
    let mut pairs = BTreeMap::new();
    for (term, list) in postings {
        let df = list.len();
        if !(2..=max_df).contains(&df) {
            continue;
        }
        let weight = match idf {
            Some(idf) => idf[term] * idf[term] / (2.0 + df as f64).ln(),
            None => 1.0 / (1.0 + df as f64).ln(),
        };
        for (a, &u) in list.iter().enumerate() {
            for &v in &list[a + 1..] {
                *pairs.entry((u, v)).or_insert(0.0_f64) += weight;
            }
        }
    }
    let mut neighborhoods = vec![Vec::new(); edges.len()];
    for ((u, v), w) in pairs {
        neighborhoods[u].push((v, w));
        neighborhoods[v].push((u, w));
    }
    for (u, mut near) in neighborhoods.into_iter().enumerate() {
        near.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let top = near.first().map_or(1.0, |x| x.1).max(1e-6);
        for (v, w) in near.into_iter().take(degree) {
            insert_edge(edges, u, v, scale * (w / top), mask);
        }
    }
}

fn semantic(edges: &mut Edges, embedder: PhysicsEmbedder, check: Check<'_>) -> Work<()> {
    let vectors = &embedder.whitened_vecs;
    let n = edges.len();
    let exact = n <= 2048;
    let order = &embedder.mrl_order;
    let code = |u: usize, band: usize| {
        let mut bits = 0u16;
        for bit in 0..10 {
            let index = order[(band * 10 + bit) % order.len()];
            if vectors[u][index] >= 0.0 {
                bits |= 1 << bit;
            }
        }
        bits
    };
    // Larger corpora: four bands of ten signed high-variance coordinates.
    let mut buckets = vec![BTreeMap::<u16, Vec<usize>>::new(); 4];
    if !exact {
        for u in 0..n {
            for (b, bucket) in buckets.iter_mut().enumerate() {
                bucket.entry(code(u, b)).or_default().push(u);
            }
        }
    }
    for u in 0..n {
        if u % 8 == 0 {
            check()?;
        }
        let mut best = Vec::new();
        if exact {
            for v in 0..n {
                if u != v {
                    let sim = dot_f64(&vectors[u], &vectors[v]);
                    if sim > 0.16 {
                        best.push((v, sim));
                    }
                }
            }
        } else {
            let mut candidates: BTreeSet<_> = edges[u].keys().copied().collect();
            for (b, bucket) in buckets.iter().enumerate() {
                let list = &bucket[&code(u, b)];
                candidates.extend(
                    list.iter()
                        .step_by((list.len() / 24).max(1))
                        .take(24)
                        .copied(),
                );
            }
            candidates.remove(&u);
            for v in candidates {
                let sim = dot_f64(&vectors[u], &vectors[v]);
                if sim > 0.24 {
                    best.push((v, sim));
                }
            }
        }
        best.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (v, sim) in best.into_iter().take(if exact { 8 } else { 6 }) {
            insert_edge(edges, u, v, 0.90 * sim, 2);
            insert_edge(edges, v, u, 0.90 * sim, 2);
        }
    }
    Ok(())
}

/// Numeric IDs are stable positions in the original text slice. Times are
/// stored in milliseconds so even sub-second turns have a definite order.
pub struct MemoryGraph {
    pub n: usize,
    pub timestamps: Vec<u64>,
    pub has_time_spread: bool,
    pub active: Vec<bool>,
    /// Adjacency list: `(neighbor, weight, edge_kind_mask)`
    /// bit 0 = entity/rare-term, bit 1 = physics semantic kNN, bit 2 = temporal chain, bit 3 = bigram bridge
    pub adj: Vec<Vec<(usize, f64, u8)>>,
    pub deg: Vec<f64>,
    pub(crate) texts: Vec<String>,
    dim: usize,
    bg_rank: usize,
    span_seconds: f64,
}

impl MemoryGraph {
    /// Build from a single visible corpus and its timestamps in seconds.
    pub fn build(texts: &[String], timestamps: &[u64]) -> Self {
        Self::build_checked(
            texts.to_vec(),
            millis(timestamps, texts.len()),
            256,
            12,
            &|| Ok(()),
        )
        .expect("no deadline")
    }

    pub(crate) fn build_checked(
        texts: Vec<String>,
        timestamps: Vec<u64>,
        dim: usize,
        bg_rank: usize,
        check: Check<'_>,
    ) -> Work<Self> {
        check()?;
        let n = texts.len();
        let mut edge_acc = vec![BTreeMap::new(); n];
        let mut words = BTreeMap::<String, Vec<usize>>::new();
        let mut phrases = BTreeMap::<String, Vec<usize>>::new();
        for (i, t) in texts.iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            let toks = tokenize_words(t);
            for pair in toks.windows(2) {
                let list = phrases
                    .entry(format!("{}\x1f{}", pair[0], pair[1]))
                    .or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
            for term in toks {
                let list = words.entry(term).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
        }
        let nf = n.max(1) as f64;
        let raw_idf: BTreeMap<String, f64> = words
            .iter()
            .map(|(k, v)| {
                let df = v.len() as f64;
                (
                    k.clone(),
                    ((nf - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.01),
                )
            })
            .collect();
        check()?;
        bridges(&mut edge_acc, &words, Some(&raw_idf));
        bridges(&mut edge_acc, &phrases, None);
        drop((words, phrases));
        check()?;
        let embedder = PhysicsEmbedder::build(&texts, &raw_idf, dim, bg_rank, check)?;
        check()?;
        semantic(&mut edge_acc, embedder, check)?;
        let order = chronology(&timestamps, &vec![true; n]);
        let span = timestamps.iter().max().unwrap_or(&0) - timestamps.iter().min().unwrap_or(&0);
        if span > 0 {
            for (i, &u) in order.iter().enumerate() {
                for (&v, base) in order[i + 1..].iter().zip([0.62, 0.26, 0.12]) {
                    let dt = timestamps[v].abs_diff(timestamps[u]) as f64 / 1000.0;
                    let weight = base * (-dt / 7200.0).exp().max(0.20);
                    insert_edge(&mut edge_acc, u, v, weight, 4);
                    insert_edge(&mut edge_acc, v, u, weight, 4);
                }
            }
        }
        // Finalize compact sorted adjacency & degrees
        let mut adj = Vec::with_capacity(n);
        let mut deg = Vec::with_capacity(n);
        for map in edge_acc {
            let mut list: Vec<(usize, f64, u8)> =
                map.into_iter().map(|(v, (w, k))| (v, w, k)).collect();
            list.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            list.truncate(20);
            let d: f64 = list.iter().map(|x| x.1).sum();
            adj.push(list);
            deg.push(d);
        }

        Ok(Self {
            n,
            texts,
            timestamps,
            has_time_spread: span > 0,
            span_seconds: span as f64 / 1000.0,
            dim,
            bg_rank,
            active: vec![true; n],
            adj,
            deg,
        })
    }

    /// Edges are directional after capping. Removing incident edges alone
    /// would also leave stale IDF, whitening, kNN and temporal adjacency.
    /// Rebuild on survivors, then restore their original external IDs.
    pub fn erase_doc(&mut self, id: usize) -> bool {
        if id >= self.n || !self.active[id] {
            return false;
        }
        self.active[id] = false;
        self.texts[id].clear();
        self.timestamps[id] = 0;
        self.adj[id].clear();
        self.deg[id] = 0.0;
        let ids: Vec<_> = (0..self.n).filter(|&i| self.active[i]).collect();
        let texts = ids.iter().map(|&i| self.texts[i].clone()).collect();
        let times = ids.iter().map(|&i| self.timestamps[i]).collect();
        let fresh = Self::build_checked(texts, times, self.dim, self.bg_rank, &|| Ok(()))
            .expect("no deadline");
        self.has_time_spread = fresh.has_time_spread;
        self.span_seconds = fresh.span_seconds;
        for ((&i, links), deg) in ids.iter().zip(fresh.adj).zip(fresh.deg) {
            self.adj[i] = links
                .into_iter()
                .map(|(j, w, kind)| (ids[j], w, kind))
                .collect();
            self.deg[i] = deg;
        }
        true
    }

    /// Hub-suppressed personalized PageRank and the same walk without seed hits.
    pub fn run_ppr_both(
        &self,
        seeds: &[(usize, f64)],
        alpha: f64,
        iters: usize,
        rows: usize,
    ) -> (Hits, Hits) {
        self.run_ppr_both_with_gamma(seeds, alpha, Self::DEFAULT_GAMMA, iters, rows)
    }

    pub(crate) const DEFAULT_GAMMA: f64 = 0.62;

    pub(crate) fn run_ppr_both_with_gamma(
        &self,
        seeds: &[(usize, f64)],
        alpha: f64,
        gamma: f64,
        iters: usize,
        rows: usize,
    ) -> (Hits, Hits) {
        if seeds.is_empty() || self.n == 0 {
            return (Vec::new(), Vec::new());
        }
        let n = self.n;
        let mut s_vec: Vec<(usize, f64)> = Vec::with_capacity(seeds.len());
        let mut s_sum = 0.0;
        let mut s_dense = vec![0.0_f64; n];
        for &(id, w) in seeds {
            if id < n && self.active[id] && w > 0.0 {
                s_dense[id] += w;
                s_sum += w;
            }
        }
        if s_sum <= 1e-12 {
            return (Vec::new(), Vec::new());
        }
        let mut p = vec![0.0_f64; n];
        let mut active_list: Vec<usize> = Vec::with_capacity(n.min(4096));
        for &(id, _) in seeds {
            if id < n && s_dense[id] > 0.0 && p[id] == 0.0 {
                let v = s_dense[id] / s_sum;
                s_dense[id] = v;
                s_vec.push((id, v));
                p[id] = v;
                active_list.push(id);
            }
        }

        let inv_du: Vec<f64> = self
            .deg
            .iter()
            .map(|&d| {
                if d > 1e-12 {
                    1.0 / d.powf(1.0 - gamma)
                } else {
                    0.0
                }
            })
            .collect();
        let inv_dv: Vec<f64> = self
            .deg
            .iter()
            .map(|&d| if d > 1e-12 { 1.0 / d.powf(gamma) } else { 0.0 })
            .collect();

        let mut next = vec![0.0_f64; n];
        let mut touched: Vec<usize> = Vec::with_capacity(n.min(4096));
        let mut in_touched = vec![false; n];

        for _ in 0..iters {
            touched.clear();
            for &(id, sv) in &s_vec {
                next[id] += alpha * sv;
                if !in_touched[id] {
                    in_touched[id] = true;
                    touched.push(id);
                }
            }
            for &u in &active_list {
                let mass = p[u];
                p[u] = 0.0;
                if mass < 1e-6 || !self.active[u] || inv_du[u] == 0.0 {
                    continue;
                }
                let base = (1.0 - alpha) * mass * inv_du[u];
                for &(v, w, _) in &self.adj[u] {
                    if !self.active[v] || inv_dv[v] == 0.0 {
                        continue;
                    }
                    let push = base * w * inv_dv[v];
                    if push > 1e-9 {
                        next[v] += push;
                        if !in_touched[v] {
                            in_touched[v] = true;
                            touched.push(v);
                        }
                    }
                }
            }
            let mut tot = 0.0;
            for &id in &touched {
                tot += next[id];
            }
            let inv_tot = if tot > 1e-12 { 1.0 / tot } else { 1.0 };
            active_list.clear();
            for &id in &touched {
                let val = next[id] * inv_tot;
                next[id] = 0.0;
                in_touched[id] = false;
                if val >= 1e-6 {
                    p[id] = val;
                    active_list.push(id);
                }
            }
        }

        let mut full: Vec<(usize, f32)> = Vec::with_capacity(active_list.len());
        let mut disc: Vec<(usize, f32)> = Vec::with_capacity(active_list.len());
        for &id in &active_list {
            let val = p[id];
            if val > 1e-6 {
                full.push((id, val as f32));
                if s_dense[id] == 0.0 {
                    disc.push((id, val as f32));
                }
            }
        }
        full.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        full.truncate(rows);
        disc.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        disc.truncate(rows);
        (full, disc)
    }

    pub fn run_ppr(
        &self,
        seeds: &[(usize, f64)],
        alpha: f64,
        iters: usize,
        rows: usize,
        discover_only: bool,
    ) -> Vec<(usize, f32)> {
        let (full, disc) = self.run_ppr_both(seeds, alpha, iters, rows);
        if discover_only { disc } else { full }
    }

    /// ARM: `recall_graph.arm.temporal_phase_ppr` — Directed Temporal-Causal PPR (`before` vs `after` vs `timeline`)
    /// Modulates transitions by directional causal factor `exp(beta * polarity * tanh((t_v - t_u)/tau))`.
    pub fn run_temporal_phase_ppr(
        &self,
        question: &str,
        seeds: &[(usize, f64)],
        rows: usize,
    ) -> Vec<(usize, f32)> {
        if seeds.is_empty() || self.n == 0 {
            return Vec::new();
        }
        let pol = detect_temporal_polarity(question);
        if !self.has_time_spread || pol == TemporalPolarity::Neutral {
            // Fall back cleanly to Multi-Scale Heat-Kernel Diffusion
            return self.run_heat_kernel(seeds, 1.35, 5, rows);
        }

        let mut s_map: BTreeMap<usize, f64> = BTreeMap::new();
        let mut s_sum = 0.0;
        for &(id, w) in seeds {
            if id < self.n && self.active[id] && w > 0.0 {
                *s_map.entry(id).or_insert(0.0) += w;
                s_sum += w;
            }
        }
        if s_sum <= 1e-12 {
            return Vec::new();
        }
        for v in s_map.values_mut() {
            *v /= s_sum;
        }

        let span = self.span_seconds.max(60.0);
        let tau = (span * 0.08).max(120.0);

        // Helper for directional flow with polarity `dir_sign` in {-1.0, +1.0}
        let run_dir = |dir_sign: f64| -> BTreeMap<usize, f64> {
            let mut p = s_map.clone();
            let alpha = 0.22;
            let beta = 1.15;
            for _ in 0..14 {
                let mut next: BTreeMap<usize, f64> = BTreeMap::new();
                for (&id, &sv) in &s_map {
                    *next.entry(id).or_insert(0.0) += alpha * sv;
                }
                for (&u, &mass) in &p {
                    if mass < 1e-7 || !self.active[u] || self.adj[u].is_empty() {
                        continue;
                    }
                    let tu = self.timestamps[u] as f64;
                    let mut denom = 0.0;
                    let mut tmp: Vec<(usize, f64)> = Vec::with_capacity(self.adj[u].len());
                    for &(v, w, kind) in &self.adj[u] {
                        if !self.active[v] {
                            continue;
                        }
                        let dt = ((self.timestamps[v] as f64) - tu) / 1000.0;
                        let causal_boost = (beta * dir_sign * (dt / tau).tanh()).exp();
                        // Emphasize temporal chain + entity edges for causal transitions
                        let kind_mult = if (kind & 4) != 0 { 1.35 } else { 1.0 };
                        let eff_w = w * causal_boost * kind_mult;
                        denom += eff_w;
                        tmp.push((v, eff_w));
                    }
                    if denom <= 1e-12 {
                        continue;
                    }
                    let scale = (1.0 - alpha) * mass / denom;
                    for (v, eff_w) in tmp {
                        *next.entry(v).or_insert(0.0) += scale * eff_w;
                    }
                }
                p = next;
            }
            p
        };

        let merged: BTreeMap<usize, f64> = match pol {
            TemporalPolarity::Forward => run_dir(1.0),
            TemporalPolarity::Backward => run_dir(-1.0),
            TemporalPolarity::TimelineSpread => {
                // Bidirectional wave: captures BOTH earliest origin and latest update
                let fwd = run_dir(1.0);
                let bwd = run_dir(-1.0);
                let mut m = fwd;
                for (id, v) in bwd {
                    let e = m.entry(id).or_insert(0.0);
                    *e = (*e + v) * 0.5 + (*e * v).sqrt() * 0.25;
                }
                m
            }
            TemporalPolarity::Neutral => unreachable!(),
        };

        let mut ranked: Vec<(usize, f32)> = merged
            .into_iter()
            .filter(|&(_, v)| v > 1e-7)
            .map(|(id, v)| (id, v as f32))
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(rows);
        ranked
    }

    /// ARM: `recall_graph.arm.graph_heat` — Multi-Scale Heat-Kernel Diffusion (flat-Vec fast path!).
    pub fn run_heat_kernel(
        &self,
        seeds: &[(usize, f64)],
        tau: f64,
        steps: usize,
        rows: usize,
    ) -> Vec<(usize, f32)> {
        if seeds.is_empty() || self.n == 0 {
            return Vec::new();
        }
        let n = self.n;
        let mut cur = vec![0.0_f64; n];
        let mut s_sum = 0.0;
        for &(id, w) in seeds {
            if id < n && self.active[id] && w > 0.0 {
                cur[id] += w;
                s_sum += w;
            }
        }
        if s_sum <= 1e-12 {
            return Vec::new();
        }
        let mut active_list: Vec<usize> = Vec::with_capacity(n.min(4096));
        let mut acc = vec![0.0_f64; n];
        let mut acc_touched: Vec<usize> = Vec::with_capacity(n.min(4096));
        let mut in_acc = vec![false; n];
        let mut coeff = (-tau).exp();
        for &(id, _) in seeds {
            if id < n && cur[id] > 0.0 && !in_acc[id] {
                cur[id] /= s_sum;
                active_list.push(id);
                acc[id] += coeff * cur[id];
                in_acc[id] = true;
                acc_touched.push(id);
            }
        }
        let inv_sqrt_d: Vec<f64> = self
            .deg
            .iter()
            .map(|&d| if d > 1e-12 { 1.0 / d.sqrt() } else { 0.0 })
            .collect();
        let mut next = vec![0.0_f64; n];
        let mut touched: Vec<usize> = Vec::with_capacity(n.min(4096));
        let mut in_touched = vec![false; n];

        for k in 1..=steps {
            coeff *= tau / (k as f64);
            touched.clear();
            for &u in &active_list {
                let mass = cur[u];
                cur[u] = 0.0;
                if mass < 1e-6 || !self.active[u] || inv_sqrt_d[u] == 0.0 {
                    continue;
                }
                let base = mass * inv_sqrt_d[u];
                for &(v, w, _) in &self.adj[u] {
                    if !self.active[v] || inv_sqrt_d[v] == 0.0 {
                        continue;
                    }
                    let push = base * w * inv_sqrt_d[v];
                    if push > 1e-9 {
                        next[v] += push;
                        if !in_touched[v] {
                            in_touched[v] = true;
                            touched.push(v);
                        }
                    }
                }
            }
            active_list.clear();
            for &id in &touched {
                let val = next[id];
                next[id] = 0.0;
                in_touched[id] = false;
                if val >= 1e-6 {
                    cur[id] = val;
                    active_list.push(id);
                    acc[id] += coeff * val;
                    if !in_acc[id] {
                        in_acc[id] = true;
                        acc_touched.push(id);
                    }
                }
            }
        }
        let mut ranked: Vec<(usize, f32)> = acc_touched
            .into_iter()
            .filter_map(|id| {
                let v = acc[id];
                (v > 1e-6).then_some((id, v as f32))
            })
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(rows);
        ranked
    }
}

/// Second-stage Corpus-Graph Adaptive Reranking (MacAvaney et al. GAR) strictly over the
/// isolated partition's `MemoryGraph`:
///   - Takes fused Round-1 scores `r1_scores`,
///   - Diffuses normalized relevance across 1-hop graph neighbors (both pulling missed indirect
///     neighbors INTO the candidate pool AND quantifying neighborhood corroboration for every
///     candidate),
///   - Erased nodes (`!graph.active[u]`) receive and emit strictly **`0.0` residual flow**
pub fn run_gar_corpus_graph(
    graph: &MemoryGraph,
    r1_scores: &[(usize, f64)],
    top_k: usize,
) -> (Vec<(usize, f32)>, BTreeMap<usize, f64>) {
    if r1_scores.is_empty() || graph.n == 0 {
        return (Vec::new(), BTreeMap::new());
    }
    let visible = r1_scores
        .iter()
        .filter(|&&(i, s)| i < graph.n && graph.active[i] && s > 0.0);
    let top_s = visible
        .clone()
        .map(|x| x.1)
        .fold(0.0_f64, f64::max)
        .max(1e-6);

    let mut r1_norm: BTreeMap<usize, f64> = BTreeMap::new();
    for &(id, s) in visible.take(60) {
        r1_norm.insert(id, (s / top_s).clamp(0.0, 1.2));
    }

    // 1-hop forward diffusion from active Round-1 seeds over the isolated MemoryGraph
    let mut nbr_support: BTreeMap<usize, f64> = BTreeMap::new();
    for (&u, &su) in &r1_norm {
        let mut deg = 0.0_f64;
        for &(v, w, _) in &graph.adj[u] {
            if v < graph.n && graph.active[v] && w > 0.0 {
                deg += w;
            }
        }
        if deg <= 1e-12 {
            continue;
        }
        let inv_deg = 1.0 / deg.powf(0.75);
        for &(v, w, _) in &graph.adj[u] {
            if v != u && v < graph.n && graph.active[v] && w > 0.0 {
                *nbr_support.entry(v).or_insert(0.0) += su * (w * inv_deg);
            }
        }
    }

    let max_nbr = nbr_support
        .values()
        .copied()
        .fold(0.0_f64, f64::max)
        .max(1e-6);
    let mut norm_nbr: BTreeMap<usize, f64> = BTreeMap::new();
    for (id, v) in nbr_support {
        norm_nbr.insert(id, (v / max_nbr).clamp(0.0, 1.2));
    }

    let mut all_ids: BTreeSet<usize> = r1_norm.keys().copied().collect();
    all_ids.extend(norm_nbr.keys().copied());

    let mut out: Vec<(usize, f32)> = all_ids
        .into_iter()
        .filter(|&id| id < graph.n && graph.active[id])
        .map(|id| {
            let s1 = r1_norm.get(&id).copied().unwrap_or(0.0);
            let sn = norm_nbr.get(&id).copied().unwrap_or(0.0);
            let gar = 0.54 * s1 + 0.46 * sn;
            (id, gar as f32)
        })
        .collect();
    out.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(top_k);
    (out, norm_nbr)
}
