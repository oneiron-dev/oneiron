//! Explicit SSH bundle and Slater-Pauli selection for both the original
//! field and its seeded repacking. No pairwise Gram cache survives a call.
use super::*;
use crate::math::norm_f64;

fn spinor(t: &Turn, elapsed: f64, sharp: f64) -> Vec<f64> {
    let wt = 0.52 * (1. - sharp) + 0.12 * sharp;
    let ws = (1. - wt * wt).sqrt();
    let mut base: Vec<_> = t.phi[1].iter().map(|x| ws * x).collect();
    // Eight frequencies on the unit sphere, relative to this room only.
    for k in 0..8 {
        let (s, c) = (elapsed / 10_f64.powi(k)).sin_cos();
        base.extend([s, c].map(|x| x * wt / 8_f64.sqrt()));
    }
    let gamma = 1.05 * (t.packets().len() as f64).ln().tanh();
    let (s, c) = gamma.sin_cos();
    base.iter()
        .map(|x| c * x)
        .chain(base.iter().map(|x| s * x))
        .collect()
}

impl TriBandEngine {
    pub(super) fn explicit_pack(
        &self,
        scores: &[f64],
        sharp: f64,
        k: usize,
        valid: &[bool],
        check: Check<'_>,
    ) -> Work<Vec<usize>> {
        check()?;
        let mut pool = top(scores, scores.len());
        pool.retain(|&i| valid[i]);
        pool.truncate(96.max(4 * k));
        let Some(&first) = pool.first() else {
            return Ok(Vec::new());
        };
        let hi = scores[first];
        let lo = scores[pool[pool.len() - 1]];
        let base: Vec<_> = pool
            .iter()
            .map(|&i| {
                if hi > lo + 1e-12 {
                    (scores[i] - lo) / (hi - lo)
                } else {
                    1.
                }
            })
            .collect();
        let origin = self
            .turns
            .iter()
            .map(|t| t.seconds)
            .fold(f64::INFINITY, f64::min);
        let vectors: Vec<_> = pool
            .iter()
            .map(|&i| spinor(&self.turns[i], self.turns[i].seconds - origin, sharp))
            .collect();
        let mut chosen = Vec::new();
        let mut basis: Vec<Vec<f64>> = Vec::new();
        let mut residual = vec![1.05_f64; pool.len()];
        let mut used = vec![false; pool.len()];
        for _ in 0..k.min(pool.len()) {
            check()?;
            let gain = |i: usize| base[i] + 0.35 * 0.5 * residual[i].max(1e-9).ln();
            let Some(best) = (0..pool.len()).filter(|&i| !used[i]).max_by(|&a, &b| {
                gain(a)
                    .total_cmp(&gain(b))
                    .then_with(|| pool[b].cmp(&pool[a]))
            }) else {
                break;
            };
            used[best] = true;
            chosen.push(pool[best]);
            if chosen.len() == k {
                break;
            }
            let mut v = vectors[best].clone();
            for u in &basis {
                axpy_f64(&mut v, u, -dot_f64(u, &vectors[best]));
            }
            let length = norm_f64(&v);
            if length > 1e-9 {
                for x in &mut v {
                    *x /= length;
                }
                for (j, x) in vectors.iter().enumerate().filter(|(j, _)| !used[*j]) {
                    let dot = dot_f64(x, &v);
                    residual[j] = (residual[j] - dot * dot).max(1e-9);
                }
                basis.push(v);
            }
        }
        Ok(chosen)
    }
}
