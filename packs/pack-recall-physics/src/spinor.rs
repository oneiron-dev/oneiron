//! Local operators, rebuilt from this read alone. No rank-one subtraction
//! can leave a rounding residual or stale IDF after an erase.
mod encode;
mod lemma;
pub(crate) mod ridge;
use crate::arms;
use crate::corpus::{Check, Hits, Work, option};
use crate::math::{axpy_f64, ordered_scores};
use core_pack_api::base::register::Name;
use encode::{encode_raw_spinor, tokenize_words, top_eigenmodes, whiten};
use forms_recall_ranking::ArmAsked;
use lemma::{LemmaSpanIndex, run_phys_prf_round2, search_maxsim};
use std::collections::{BTreeMap, BTreeSet};

fn idf(n: usize, df: usize) -> f64 {
    (((n - df) as f64 + 0.5) / (df as f64 + 0.5) + 1.0)
        .ln()
        .max(0.01)
}

fn raw_idf(texts: &[String], check: Check<'_>) -> Work<BTreeMap<String, f64>> {
    let mut df = BTreeMap::new();
    for (i, text) in texts.iter().enumerate() {
        if i % 32 == 0 {
            check()?;
        }
        for token in tokenize_words(text).into_iter().collect::<BTreeSet<_>>() {
            *df.entry(token).or_insert(0) += 1;
        }
    }
    Ok(df
        .into_iter()
        .map(|(t, f)| (t, idf(texts.len(), f)))
        .collect())
}

fn prepare(
    asked: &ArmAsked,
    texts: &[String],
    ridge: bool,
    check: Check<'_>,
) -> Work<(PhysicsEmbedder, BTreeMap<String, f64>)> {
    let dim = option(
        asked,
        "dim",
        if texts.len() > 1024 { 256 } else { 512 },
        64,
        1024,
    )
    .next_power_of_two();
    let rank = option(asked, "bg_rank", 12, 4, 24);
    let idf = raw_idf(texts, check)?;
    let room = PhysicsEmbedder::build(texts, &idf, dim, rank, ridge, check)?;
    check()?;
    Ok((room, idf))
}

fn parameter(asked: &ArmAsked, key: &str, default: f64, min: f64, max: f64) -> f64 {
    asked
        .with
        .get(key)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(default)
        .clamp(min, max)
}

/// The flag says whether a local ridge dropped scored hits to fit `k`.
pub(crate) fn search(
    name: &Name,
    asked: &ArmAsked,
    texts: &[String],
    ids: Option<&[&str]>,
    seeds: &[usize],
    k: usize,
    check: Check<'_>,
) -> Work<(Hits, bool)> {
    let ridge = *name == arms::PHYS_RIDGE;
    let (room, idf) = prepare(asked, texts, ridge, check)?;
    let q = &asked.question;
    if ridge {
        return Ok((room.search_phys_ridge(q, &idf, k, check)?, false));
    }
    if *name == arms::LOCAL_RIDGE_QPROJ || *name == arms::CAUSAL_CHOL_RIDGE {
        let local = room.local_query(asked, &idf, ids, k, check)?;
        return if *name == arms::LOCAL_RIDGE_QPROJ {
            local.project(asked, k, check)
        } else {
            local.causal(asked, k, check)
        };
    }
    if *name == arms::PHYS_EMBED {
        let query = room.embed_query(q, &idf);
        let (hits, _) = room.search_phys_embed_with_query(&query, ids, k, check)?;
        return Ok((hits, false));
    }
    if *name == arms::PHYS_EMBED_SLATER {
        let lam = parameter(asked, "pauli_lam", 0.55, 0.0, 2.0);
        return Ok((room.search_phys_embed_slater(q, &idf, k, lam), false));
    }
    if *name == arms::PHYS_MAXSIM {
        let lemma_idf = LemmaSpanIndex::build(texts, check)?.lemma_idf;
        check()?;
        return Ok((
            search_maxsim(texts, q, &idf, &lemma_idf, &room, k, check)?,
            false,
        ));
    }
    let lemmas = LemmaSpanIndex::build(texts, check)?;
    check()?;
    let anchors = if seeds.is_empty() {
        room.search_phys_embed(q, &idf, 8).0
    } else {
        seeds.iter().map(|&id| (id, 1.0)).collect()
    };
    Ok((
        run_phys_prf_round2(q, &anchors, &room, &lemmas, &idf, k),
        false,
    ))
}

pub(crate) fn search_with_local_ridges(
    asked: &ArmAsked,
    texts: &[String],
    ids: &[&str],
    rows: usize,
    check: Check<'_>,
) -> Work<(Hits, Hits, Hits)> {
    let (room, idf) = prepare(asked, texts, false, check)?;
    room.search_phys_embed_with_local_ridges(asked, &idf, ids, rows, check)
}

// Gate rows are already in RowKey order. Library rows retain their original
// accumulation order, so break score ties by their external IDs instead.
fn by_id(ids: Option<&[&str]>, i: usize, j: usize) -> std::cmp::Ordering {
    match ids {
        Some(ids) => ids[i].cmp(ids[j]).then_with(|| i.cmp(&j)),
        None => i.cmp(&j),
    }
}

struct EmbedQueryOutput {
    whitened: Vec<f64>,
    bg_suppress_ratio: f64,
}

struct PhysicsEmbedder {
    dim: usize,
    n_active: usize,
    raw_vecs: Vec<Vec<f64>>,
    mean_x: Vec<f64>,
    bg_modes: Vec<(f64, Vec<f64>)>,
    whitened_vecs: Vec<Vec<f64>>,
}

impl PhysicsEmbedder {
    fn build(
        texts: &[String],
        idf: &BTreeMap<String, f64>,
        dim: usize,
        rank: usize,
        ridge: bool,
        check: Check<'_>,
    ) -> Work<Self> {
        let mut raw_vecs = Vec::with_capacity(texts.len());
        let mut mean_x = vec![0.; dim];
        for (i, text) in texts.iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            let x = encode_raw_spinor(text, idf, dim);
            axpy_f64(&mut mean_x, &x, 1.0);
            raw_vecs.push(x);
        }
        for x in &mut mean_x {
            *x /= texts.len() as f64;
        }
        let mut room = Self {
            dim,
            n_active: texts.len(),
            raw_vecs,
            mean_x,
            bg_modes: vec![],
            whitened_vecs: vec![],
        };
        if !ridge {
            let effective = rank.min(room.n_active / 8);
            if effective > 0 {
                let cov = room.scatter(1.0, check)?;
                room.bg_modes = top_eigenmodes(cov, dim, effective, check)?;
            }
            check()?;
            // Non-ridge scorers need only the whitened rows. Release each raw
            // buffer as its replacement is produced; retain the outer allocation.
            let mut vectors = std::mem::take(&mut room.raw_vecs);
            for v in &mut vectors {
                *v = room.whiten_raw_vector(v);
            }
            room.whitened_vecs = vectors;
        }
        Ok(room)
    }

    /// Covariance for ZCA (full centering); unscaled, partially centered
    /// second moment for Ridge (the 0.35 common-mode correction).
    fn scatter(&self, center: f64, check: Check<'_>) -> Work<Vec<f64>> {
        let d = self.dim;
        let mut a = vec![0.; d * d];
        for (i, x) in self.raw_vecs.iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            for (j, row) in a.chunks_exact_mut(d).enumerate() {
                axpy_f64(&mut row[j..], &x[j..], x[j]);
            }
        }
        let n = self.n_active as f64;
        for i in 0..d {
            for j in i..d {
                let x = a[i * d + j];
                let mean = self.mean_x[i] * self.mean_x[j];
                let y = if center == 1.0 {
                    x / n - mean
                } else {
                    x - center * n * mean
                };
                a[i * d + j] = y;
                a[j * d + i] = y;
            }
        }
        Ok(a)
    }

    fn apply_soft_zca(&self, raw: &[f64]) -> (Vec<f64>, f64) {
        let d = self.dim;
        let raw_norm = raw.iter().map(|x| x * x).sum::<f64>().sqrt();
        if !raw_norm.is_finite() || raw_norm <= 1e-12 {
            return (vec![0.0_f64; d], 0.0);
        }
        let alpha_mu = if self.n_active >= 20 { 0.35 } else { 0.0 };
        let mut v = vec![0.0_f64; d];
        for i in 0..d {
            v[i] = raw[i] - alpha_mu * self.mean_x[i];
        }
        let pre_norm = v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
        let post_norm = whiten(&mut v, &self.bg_modes, self.n_active);
        let ratio = (post_norm / pre_norm).clamp(0.0, 1.0);
        (v, ratio)
    }

    pub fn whiten_raw_vector(&self, raw: &[f64]) -> Vec<f64> {
        self.apply_soft_zca(raw).0
    }

    /// Project the query into the same whitened coordinates as the documents.
    pub fn embed_query(&self, question: &str, idf_map: &BTreeMap<String, f64>) -> EmbedQueryOutput {
        let raw = encode_raw_spinor(question, idf_map, self.dim);
        let (whitened, bg_ratio) = self.apply_soft_zca(&raw);
        EmbedQueryOutput {
            whitened,
            bg_suppress_ratio: bg_ratio,
        }
    }
    /// Return hits in descending whitened cosine order and a confidence estimate from the peak
    /// score and its separation from the bulk.
    pub fn search_phys_embed(
        &self,
        question: &str,
        idf_map: &BTreeMap<String, f64>,
        rows: usize,
    ) -> (Vec<(usize, f32)>, f64) {
        let q = self.embed_query(question, idf_map);
        self.search_phys_embed_with_query(&q, None, rows, &|| Ok(()))
            .expect("no deadline")
    }

    fn search_phys_embed_with_query(
        &self,
        q: &EmbedQueryOutput,
        ids: Option<&[&str]>,
        rows: usize,
        check: Check<'_>,
    ) -> Work<(Hits, f64)> {
        let mut scores: Vec<(usize, f64)> = Vec::with_capacity(self.n_active);
        for (i, dv) in self.whitened_vecs.iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            if dv.is_empty() {
                continue;
            }
            let dot = crate::math::dot_f64(&q.whitened, dv);
            if dot > 0.0 {
                scores.push((i, dot));
            }
        }
        // A partition merge compares f32 scores. Apply that order before
        // truncation as well, so no equal-score ID is lost at the cutoff.
        scores.sort_unstable_by(|a, b| {
            let order = if ids.is_some() {
                (b.1 as f32).total_cmp(&(a.1 as f32))
            } else {
                b.1.total_cmp(&a.1)
            };
            order.then_with(|| by_id(ids, a.0, b.0))
        });

        let h_pgate_norm = if scores.len() >= 10 {
            let top1 = scores[0].1;
            let bulk = scores[5..10.min(scores.len())]
                .iter()
                .map(|x| x.1)
                .sum::<f64>()
                / (10.min(scores.len()) - 5) as f64;
            let margin = (top1 - bulk).max(0.0);
            ((top1 * 1.4 + margin * 2.2) * q.bg_suppress_ratio).clamp(0.0, 1.0)
        } else if let Some(&(_, top1)) = scores.first() {
            (top1 * q.bg_suppress_ratio).clamp(0.0, 1.0)
        } else {
            0.0
        };

        scores.truncate(rows);
        let out = scores.into_iter().map(|(k, s)| (k, s as f32)).collect();
        Ok((out, h_pgate_norm))
    }

    /// Downweight candidates already represented by the span of previously selected vectors.
    pub fn search_phys_embed_slater(
        &self,
        question: &str,
        idf_map: &BTreeMap<String, f64>,
        rows: usize,
        pauli_lam: f64,
    ) -> Vec<(usize, f32)> {
        let pool_k = (rows * 3).min(180).max(rows);
        let (pool, _) = self.search_phys_embed(question, idf_map, pool_k);
        let m = pool.len();
        let mut used = vec![false; m];
        let mut max_sim_to_chosen = vec![0.0_f64; m];
        let mut chosen_raw = Vec::with_capacity(rows.min(m));

        for step in 0..rows.min(m) {
            let mut best_i = usize::MAX;
            let mut best_val = f64::NEG_INFINITY;
            for i in 0..m {
                if used[i] {
                    continue;
                }
                let base = f64::from(pool[i].1);
                let penalty = if step == 0 {
                    0.0
                } else {
                    pauli_lam * max_sim_to_chosen[i] * max_sim_to_chosen[i]
                };
                let eff = base - penalty;
                if eff > best_val {
                    best_val = eff;
                    best_i = i;
                }
            }
            if best_i == usize::MAX || !best_val.is_finite() || best_val <= 0.0 {
                break;
            }
            used[best_i] = true;
            let doc_id = pool[best_i].0;
            chosen_raw.push((doc_id, best_val as f32));
            let vc = &self.whitened_vecs[doc_id];
            for j in 0..m {
                if !used[j] {
                    let sim = crate::math::dot_f64(vc, &self.whitened_vecs[pool[j].0]).max(0.0);
                    if sim > max_sim_to_chosen[j] {
                        max_sim_to_chosen[j] = sim;
                    }
                }
            }
        }
        ordered_scores(chosen_raw)
    }
}
