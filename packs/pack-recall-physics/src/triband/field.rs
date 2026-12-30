//! IR phase switch and localized UV packets. Project a query word at a
//! time rather than allocating three corpus-by-question matrices.
use super::*;
use crate::math::norm_f64;

type Overlap = [f64; 3];
fn project(a: &Bands, b: &Bands) -> Overlap {
    std::array::from_fn(|i| dot_f64(&a[i], &b[i]))
}

fn response([c, b, m]: Overlap, threshold: f64, power: f64, morph: f64) -> f64 {
    let gain = |x: f64| x.max(0.).powf(power);
    gain(c - 2.63 * threshold).max(0.85 * gain(b - 2.45 * threshold))
        + morph.max(0.12) * gain(m - 2.44 * threshold)
}

fn persistence(energy: &[f64], pairs: &[(usize, usize)]) -> f64 {
    let num: f64 = pairs.iter().map(|&(i, j)| energy[i] * energy[j]).sum();
    (num / (1e-12 + dot_f64(energy, energy))).clamp(0., 1.)
}

impl TriBandEngine {
    pub(super) fn fast_reuse(&self, check: Check<'_>) -> Work<Vec<f64>> {
        let mut q = vec![0.; self.dim];
        for t in &self.query {
            axpy_f64(&mut q, &t.bands[0], t.mass);
        }
        normalize(&mut q);
        let tau = 2.63 / (self.dim as f64).sqrt();
        let mut scores = vec![];
        for row in &self.turns {
            check()?;
            let mut bose = 0.;
            for term in &self.query {
                let x = dot_f64(&row.phi[0], &term.bands[0]);
                bose += (x - tau).max(0.).powf(1.5) * term.mass;
            }
            scores.push(bose);
        }
        scale(&mut scores);
        for (s, row) in scores.iter_mut().zip(&self.turns) {
            *s += 0.35 * dot_f64(&row.phi[0], &q).max(0.);
        }
        Ok(scores)
    }

    fn dark(&self, peak: f64) -> f64 {
        let d = self.dim as f64;
        let z = 38. * (d / 768.).sqrt() * (peak - 3.88 / d.sqrt());
        1. / (1. + z.clamp(-40., 40.).exp())
    }

    fn ir_masses(&self, valid: &[bool], check: Check<'_>) -> Work<Vec<(f64, f64)>> {
        let inv_d = (self.dim as f64).sqrt().recip();
        let causal = self.query.len() >= 4 && !self.pairs.is_empty();
        let mut factors = Vec::new();
        let mut highest = 0.0_f64;
        for term in &self.query {
            check()?;
            let mut ceiling = f64::NEG_INFINITY;
            let mut overlaps = vec![[0.; 3]; self.turns.len()];
            for (i, row) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
                overlaps[i] = project(&term.bands, &row.phi);
                ceiling = ceiling.max(overlaps[i][0]);
            }
            let dark = self.dark(ceiling);
            let mut energy = vec![0.; self.turns.len()];
            if causal {
                for (i, row) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
                    let mut e = response(overlaps[i], inv_d * 0.88, 1., dark);
                    for p in row.packets() {
                        e = e.max(dot_f64(&p[1], &term.bands[1]) - 1.15 * 2.45 * inv_d);
                    }
                    energy[i] = e;
                }
            }
            let rho = persistence(&energy, &self.pairs);
            highest = highest.max(rho);
            factors.push((rho, dark));
        }
        for ((rho, dark), term) in factors.iter_mut().zip(&self.query) {
            let sat = if highest > 1e-6 {
                (*rho / highest).powf(0.90)
            } else {
                1.
            };
            let weight = if causal {
                (0.22 + 0.78 * sat).max(1.05 * *dark)
            } else {
                1.
            };
            *rho = term.mass * weight;
        }
        Ok(factors)
    }

    fn infrared(
        &self,
        valid: &[bool],
        weights: &[(f64, f64)],
        check: Check<'_>,
    ) -> Work<(Vec<f64>, f64)> {
        let inv_d = (self.dim as f64).sqrt().recip();
        let mut q = empty(self.dim);
        for (term, &(mass, _)) in self.query.iter().zip(weights) {
            for (dst, src) in q.iter_mut().zip(&term.bands) {
                axpy_f64(dst, src, mass);
            }
        }
        let norms = q.map(|v| norm_f64(&v).max(1e-12));
        let n = self.turns.len();
        let mut bose = vec![0.; n];
        let mut fermi = vec![0.; n];
        let mut hol = vec![0.; n];
        let mut count = 0;
        for (i, row) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
            check()?;
            count += 1;
            let mut h = [0.; 3];
            for (term, &(mass, dark)) in self.query.iter().zip(weights) {
                let x = project(&term.bands, &row.phi);
                bose[i] += mass * response(x, inv_d, 1.5, dark);
                fermi[i] += mass * response(x, inv_d * 0.72, 0.50, dark);
                for j in 0..3 {
                    h[j] += x[j] * mass;
                }
            }
            let core = (h[0] / norms[0]).max(0.92 * h[1] / norms[1]).max(0.);
            hol[i] = 0.55 * core + 0.45 * (h[2] / norms[2]).max(0.);
        }
        let high = peak(&bose);
        let conc = if count >= 10 && high > 1e-12 {
            let sum: f64 = top(&bose, 10).iter().map(|&i| bose[i]).sum();
            high / (sum * 0.1).max(1e-12)
        } else {
            2.
        };
        let sharp = (1. / (1. + (-7.5 * (conc - 1.78)).exp())).clamp(0.08, 0.98);
        let broad = 1. - sharp;
        scale(&mut bose);
        scale(&mut fermi);
        let hmax = peak(&hol).max(1e-12);
        for i in 0..n {
            bose[i] = (0.25 + 0.75 * sharp) * bose[i]
                + 0.60 * broad * fermi[i]
                + 0.35 * sharp * hol[i]
                + 0.45 * broad * hol[i] / hmax;
        }
        scale(&mut bose);
        Ok((bose, sharp))
    }

    pub(super) fn retrieve_encoded(
        &self,
        valid: &[bool],
        check: Check<'_>,
    ) -> Work<(Vec<f64>, Vec<f64>, f64)> {
        let weights = self.ir_masses(valid, check)?;
        let (mut ir, sharp) = self.infrared(valid, &weights, check)?;
        check()?;
        let packets: Vec<_> = self
            .turns
            .iter()
            .enumerate()
            .filter(|(i, _)| valid[*i])
            .flat_map(|(i, row)| row.packets().iter().map(move |p| (i, p)))
            .collect();
        let mut energy = vec![0.; packets.len()];
        for (term, &(mass, _)) in self.query.iter().zip(&weights) {
            check()?;
            let mut ceiling = f64::NEG_INFINITY;
            let overlaps: Vec<_> = packets
                .iter()
                .map(|(_, p)| {
                    let x = project(&term.bands, p);
                    ceiling = ceiling.max(x[0]);
                    x
                })
                .collect();
            let dark = self.dark(ceiling);
            let weight = sharp * mass + (1. - sharp) * term.mass;
            for (j, &(i, _)) in packets.iter().enumerate() {
                let count = self.turns[i].packets().len() as f64;
                let threshold = (1. + 0.30 * (2. * count.ln()).sqrt()) / (self.dim as f64).sqrt();
                energy[j] += weight * response(overlaps[j], threshold, 1.5, dark);
            }
        }
        self.packet_hop(&packets, &mut energy, 0.60 * (1. - sharp), check)?;
        let mut uv = vec![0.0_f64; self.turns.len()];
        for ((i, _), e) in packets.into_iter().zip(energy) {
            uv[i] = uv[i].max(e);
        }
        scale(&mut uv);
        for (s, e) in ir.iter_mut().zip(&uv) {
            *s += (0.05 * sharp + 0.90 * (1. - sharp)) * e;
        }
        Ok((ir, uv, sharp))
    }
}
