//! Dual-lambda Ridge. Use the smaller Cholesky system, in document
//! space for small rooms (Woodbury), in feature space otherwise.
use super::{PhysicsEmbedder, encode_raw_spinor};
use crate::corpus::{Check, Hits, Work};
use crate::math::{axpy_f64, dot_f64};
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
            let l = cholesky_decompose(&a, d, check)?;
            for x in a.iter_mut().step_by(d + 1) {
                *x -= lambda;
            }
            let u = cholesky_solve(&l, d, &rhs);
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
fn cholesky_decompose(a: &[f64], d: usize, check: Check<'_>) -> Work<Vec<f64>> {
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

/// Solve `L L^T x = b` given lower-triangular Cholesky factor `L`.
fn cholesky_solve(l: &[f64], d: usize, b: &[f64]) -> Vec<f64> {
    let mut y = vec![0.0_f64; d];
    for i in 0..d {
        let mut sum = b[i];
        let row = i * d;
        for k in 0..i {
            sum -= l[row + k] * y[k];
        }
        y[i] = sum / l[row + i];
    }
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
