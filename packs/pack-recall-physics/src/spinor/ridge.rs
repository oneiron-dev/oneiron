//! Dual-lambda ridge uses the smaller of document and feature space.
//! The local ridges solve only in the space of the leading visible hits.
use super::{PhysicsEmbedder, encode_raw_spinor, parameter};
use crate::corpus::{Check, Hits, Work};
use crate::math::{axpy_f64, dot_f64, normalize};
use forms_recall_ranking::ArmAsked;
use std::collections::BTreeMap;

impl PhysicsEmbedder {
    fn solve(&self, q: &[f64], center: f64, check: Check<'_>) -> Work<[Vec<f64>; 2]> {
        let n = self.n_active;
        let dual = n < self.dim;
        // Y = X - (1 - sqrt(1-center)) mean. Then Y'Y = X'X - n center mean' mean.
        let mut y = Vec::new();
        let mut rhs = q.to_vec();
        let mut a = if dual {
            y = self.raw_vecs.clone();
            for row in &mut y {
                axpy_f64(row, &self.mean_x, (1. - center).sqrt() - 1.);
            }
            rhs = y.iter().map(|row| dot_f64(row, q)).collect();
            let mut gram = vec![0.; n * n];
            for i in 0..n {
                if i % 32 == 0 {
                    check()?;
                }
                for j in 0..=i {
                    gram[i * n + j] = dot_f64(&y[i], &y[j]);
                }
            }
            gram
        } else {
            self.scatter(center, check)?
        };
        let d = rhs.len();
        let mut weights = [Vec::new(), Vec::new()];
        for (out, lambda) in weights.iter_mut().zip([0.18, 0.90]) {
            for x in a.iter_mut().step_by(d + 1) {
                *x += lambda;
            }
            let l = cholesky_small(&a, d, check)?;
            for x in a.iter_mut().step_by(d + 1) {
                *x -= lambda;
            }
            let u = cholesky_solve_small(&l, d, &rhs);
            if dual {
                *out = q.to_vec();
                for (row, w) in y.iter().zip(u) {
                    axpy_f64(out, row, -w);
                }
                for v in out {
                    *v /= lambda;
                }
            } else {
                *out = u;
            }
        }
        Ok(weights)
    }
    pub(super) fn search_phys_ridge(
        &self,
        question: &str,
        idf_map: &BTreeMap<String, f64>,
        rows: usize,
        check: Check<'_>,
    ) -> Work<Hits> {
        let raw_q = encode_raw_spinor(question, idf_map, self.dim);
        let alpha_c = if self.n_active >= 20 { 0.35 } else { 0.0 };
        let q_c: Vec<f64> = (0..self.dim)
            .map(|i| raw_q[i] - alpha_c * self.mean_x[i])
            .collect();
        let [w_sharp, w_smooth] = self.solve(&q_c, alpha_c, check)?;
        // Scale-balanced blend of sharp (decorrelated entity) and smooth (generalized semantic) Ridge!
        let n_sh = w_sharp.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
        let n_sm = w_smooth
            .iter()
            .map(|x| x * x)
            .sum::<f64>()
            .sqrt()
            .max(1e-12);
        let w_comb: Vec<f64> = (0..self.dim)
            .map(|i| 0.65 * (w_sharp[i] / n_sh) + 0.35 * (w_smooth[i] / n_sm))
            .collect();
        let mu_dot = crate::math::dot_f64(&self.mean_x, &w_comb);

        let mut scores: Vec<(usize, f32)> = Vec::with_capacity(self.n_active);
        for (i, xv) in self.raw_vecs.iter().enumerate() {
            let s = crate::math::dot_f64(xv, &w_comb) - alpha_c * mu_dot;
            if s > 0.0 {
                scores.push((i, s as f32));
            }
        }
        scores.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        scores.truncate(rows);
        Ok(scores)
    }
}
/// Cholesky decomposition `A = L L^T` for symmetric positive-definite `d x d` matrix stored row-major.
fn cholesky_small(a: &[f64], d: usize, check: Check<'_>) -> Work<Vec<f64>> {
    let mut l = vec![0.0_f64; d * d];
    for i in 0..d {
        if i % 32 == 0 {
            check()?;
        }
        for j in 0..=i {
            let mut sum = a[i * d + j];
            let row_i = i * d;
            let row_j = j * d;
            for k in 0..j {
                sum -= l[row_i + k] * l[row_j + k];
            }
            if i == j {
                l[row_i + j] = sum.max(1e-12).sqrt();
            } else {
                l[row_i + j] = sum / l[row_j + j];
            }
        }
    }
    Ok(l)
}

fn forward_solve(l: &[f64], d: usize, b: &[f64]) -> Vec<f64> {
    let mut y = vec![0.0_f64; d];
    for i in 0..d {
        let mut sum = b[i];
        let row = i * d;
        for k in 0..i {
            sum -= l[row + k] * y[k];
        }
        y[i] = sum / l[row + i];
    }
    y
}

/// Solve `L L^T x = b` given lower-triangular Cholesky factor `L`.
fn cholesky_solve_small(l: &[f64], d: usize, b: &[f64]) -> Vec<f64> {
    let y = forward_solve(l, d, b);
    let mut x = vec![0.0_f64; d];
    for i in (0..d).rev() {
        let mut sum = y[i];
        for k in (i + 1)..d {
            sum -= l[k * d + i] * x[k];
        }
        x[i] = sum / l[i * d + i];
    }
    x
}

const LOCAL_WINDOW: usize = 128;
const CAUSAL_WINDOW: usize = 48;

/// All hit indices refer to active rows of this one narrowed room.
pub(super) struct LocalQuery<'a> {
    q_w: Vec<f64>,
    base: Hits,
    total: usize,
    z: Vec<&'a [f64]>,
    ids: Option<&'a [&'a str]>,
}

impl PhysicsEmbedder {
    pub(super) fn local_query<'a>(
        &'a self,
        asked: &ArmAsked,
        idf: &BTreeMap<String, f64>,
        ids: Option<&'a [&'a str]>,
        rows: usize,
        check: Check<'_>,
    ) -> Work<LocalQuery<'a>> {
        let q = self.embed_query(&asked.question, idf);
        let (base, _, total) =
            self.search_phys_embed_with_query(&q, ids, rows.max(LOCAL_WINDOW), check)?;
        let z = base
            .iter()
            .take(LOCAL_WINDOW)
            .map(|&(i, _)| self.whitened_vecs[i].as_slice())
            .collect();
        Ok(LocalQuery {
            q_w: q.whitened,
            base,
            total,
            z,
            ids,
        })
    }

    pub(super) fn search_phys_embed_with_local_ridges(
        &self,
        asked: &ArmAsked,
        idf: &BTreeMap<String, f64>,
        ids: &[&str],
        rows: usize,
        check: Check<'_>,
    ) -> Work<(Hits, Hits, Hits)> {
        let mut local = self.local_query(asked, idf, Some(ids), rows, check)?;
        let (r7, _) = local.project(asked, rows, check)?;
        let (r8, _) = local.causal(asked, rows, check)?;
        local.base.truncate(rows);
        Ok((local.base, r7, r8))
    }
}

impl LocalQuery<'_> {
    pub(super) fn project(
        &self,
        asked: &ArmAsked,
        rows: usize,
        check: Check<'_>,
    ) -> Work<(Hits, bool)> {
        let lam = parameter(asked, "lam", 1.0, 0.05, 10.0);
        let eta = parameter(asked, "eta", 0.35, 0.0, 2.0);
        let scores = run_local_ridge_qproj_with_qw(&self.z, &self.q_w, lam, eta, check)?;
        Ok(self.ranked(scores, rows))
    }

    pub(super) fn causal(
        &self,
        asked: &ArmAsked,
        rows: usize,
        check: Check<'_>,
    ) -> Work<(Hits, bool)> {
        let lam = parameter(asked, "lam", 0.50, 0.05, 10.0);
        let beta = parameter(asked, "beta", 0.55, 0.0, 1.0);
        let z = &self.z[..self.z.len().min(CAUSAL_WINDOW)];
        let scores = run_causal_cholesky_ridge_with_qw(z, &self.q_w, lam, beta, check)?;
        Ok(self.ranked(scores, rows))
    }

    fn ranked(&self, scores: Vec<f64>, rows: usize) -> (Hits, bool) {
        let capped = self.total > scores.len();
        let mut hits: Hits = self
            .base
            .iter()
            .zip(scores)
            .map(|(&(id, _), score)| (id, score as f32))
            .filter(|&(_, score)| score.is_finite() && score > 0.0)
            .collect();
        hits.sort_unstable_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| super::by_id(self.ids, a.0, b.0))
        });
        hits.truncate(rows);
        (hits, capped)
    }
}

/// Only the lower triangle of `Z Z^T + lam I` is read by Cholesky.
fn local_system(
    z: &[&[f64]],
    q_w: &[f64],
    lam: f64,
    check: Check<'_>,
) -> Work<(Vec<f64>, Vec<f64>)> {
    let n = z.len();
    let mut g = vec![0.0; n * n];
    let mut b = Vec::with_capacity(n);
    for (i, zi) in z.iter().enumerate() {
        check()?;
        b.push(dot_f64(zi, q_w));
        for j in 0..i {
            g[i * n + j] = dot_f64(zi, z[j]);
        }
        g[i * n + i] = dot_f64(zi, zi) + lam;
    }
    Ok((cholesky_small(&g, n, check)?, b))
}

fn run_local_ridge_qproj_with_qw(
    z: &[&[f64]],
    q_w: &[f64],
    lam: f64,
    eta: f64,
    check: Check<'_>,
) -> Work<Vec<f64>> {
    let k = z.len().min(16);
    let (chol, b) = local_system(&z[..k], q_w, lam, check)?;
    let alpha = cholesky_solve_small(&chol, k, &b);
    let mut q_proj = vec![0.0; q_w.len()];
    for (zi, weight) in z.iter().zip(alpha) {
        axpy_f64(&mut q_proj, zi, weight.max(0.0));
    }
    normalize(&mut q_proj);
    let mut q_ref = q_w.to_vec();
    axpy_f64(&mut q_ref, &q_proj, eta);
    normalize(&mut q_ref);
    check()?;
    Ok(z.iter().map(|zi| dot_f64(zi, &q_ref)).collect())
}

pub(crate) fn run_causal_cholesky_ridge_with_qw(
    z: &[&[f64]],
    q_w: &[f64],
    lam: f64,
    beta: f64,
    check: Check<'_>,
) -> Work<Vec<f64>> {
    if z.is_empty() {
        return Ok(vec![]);
    }
    let (chol, b) = local_system(z, q_w, lam, check)?;
    let mut y = forward_solve(&chol, z.len(), &b);
    // No backward solve: later hits cannot change earlier ones. Using the
    // actual pivot restores b[0] even when the first vector is not unit length.
    let scale = chol[0];
    for (score, raw) in y.iter_mut().zip(b) {
        *score = (1.0 - beta) * raw + beta * (*score * scale);
    }
    Ok(y)
}
