//! Consolidate turns into local valleys, then expand the most active
//! centroids back to members and their immediate session partners.
use super::*;

pub(crate) struct SleepValleyV6 {
    centroid: Bands,
    pub(super) members: Vec<usize>,
}

fn affinity(a: &Bands, b: &Bands) -> f64 {
    let c = dot_f64(&a[0], &b[0]);
    let bd = dot_f64(&a[1], &b[1]);
    let morph = dot_f64(&a[2], &b[2]);
    0.65 * c.max(0.85 * bd).max(0.) + 0.35 * morph.max(0.)
}

impl TriBandEngine {
    pub(crate) fn sleep_renormalize(&self, check: Check<'_>) -> Work<Vec<SleepValleyV6>> {
        let mut valleys: Vec<SleepValleyV6> = Vec::new();
        for (i, t) in self.turns.iter().enumerate() {
            check()?;
            let closest = valleys
                .iter()
                .enumerate()
                .map(|(j, v)| (j, affinity(&t.phi, &v.centroid)))
                .filter(|&(_, s)| s >= 0.40)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((j, _)) = closest {
                let v = &mut valleys[j];
                let count = v.members.len() as f64;
                for (dst, src) in v.centroid.iter_mut().zip(&t.phi) {
                    axpy_f64(dst, src, 1. / count);
                    normalize(dst);
                }
                v.members.push(i);
            } else {
                valleys.push(SleepValleyV6 {
                    centroid: t.phi.clone(),
                    members: vec![i],
                });
            }
        }
        valleys.retain(|v| v.members.len() >= 4);
        Ok(valleys)
    }

    pub(super) fn sleep_query(&self, k: usize, check: Check<'_>) -> Work<Vec<bool>> {
        let valleys = self.sleep_renormalize(check)?;
        if valleys.is_empty() {
            return Ok(vec![true; self.turns.len()]);
        }
        let mut graph = vec![vec![]; valleys.len()];
        let mut activations = Vec::new();
        for (i, v) in valleys.iter().enumerate() {
            check()?;
            let score = self
                .query
                .iter()
                .map(|t| t.mass * affinity(&t.bands, &v.centroid))
                .sum::<f64>();
            activations.push(score);
            for (j, u) in valleys.iter().enumerate().take(i) {
                let w = affinity(&u.centroid, &v.centroid);
                if w >= 0.08 {
                    graph[i].push((j, w));
                    graph[j].push((i, w));
                }
            }
        }
        for row in &mut graph {
            let total: f64 = row.iter().map(|(_, w)| w).sum();
            for (_, w) in row {
                *w /= total;
            }
        }
        let scores = real_sor(&activations, &graph);
        let mut mask = vec![false; self.turns.len()];
        for vi in top(&scores, 16.max(2 * k)) {
            for &i in &valleys[vi].members {
                mask[i] = true;
                for &(j, _) in &self.adj[i] {
                    mask[j] = true;
                }
            }
        }
        Ok(mask)
    }
}

fn real_sor(f0: &[f64], graph: &[Vec<(usize, f64)>]) -> Vec<f64> {
    let mut active = vec![false; f0.len()];
    for i in top(f0, 112) {
        active[i] = true;
        for &(j, _) in &graph[i] {
            active[j] = true;
        }
    }
    let mut f = f0.to_vec();
    for _ in 0..4 {
        let mut next = f.clone();
        for (i, row) in graph.iter().enumerate().filter(|(i, _)| active[*i]) {
            let sum: f64 = row.iter().map(|&(j, w)| w * f[j]).sum();
            next[i] = (-0.65 * f[i] + 1.65 * (0.56 * f0[i] + 0.44 * sum)).max(0.);
        }
        f = next;
    }
    f
}
