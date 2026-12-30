//! Local wave-packet and temporal couplings. Only a valley shortlist's
//! valid turns participate, even in background subtraction and echoes.
use super::*;

impl TriBandEngine {
    pub(super) fn packet_hop(
        &self,
        packets: &[(usize, &Bands)],
        energy: &mut [f64],
        beta: f64,
        check: Check<'_>,
    ) -> Work<()> {
        let high = peak(energy);
        if high <= 1e-12 || self.turns.iter().all(|t| t.session == 0) {
            return Ok(());
        }
        let mut wave = vec![(0., 0.); energy.len()];
        for (i, &(a, src)) in packets.iter().enumerate() {
            if energy[i] / high <= 0.22 {
                continue;
            }
            check()?;
            let mut weights = Vec::with_capacity(energy.len());
            for &(b, dst) in packets {
                let w = if self.turns[a].session == self.turns[b].session {
                    0.
                } else {
                    (8. * dot_f64(&src[1], &dst[1])).exp()
                };
                weights.push(w);
            }
            let ids = top(&weights, 4);
            let sum: f64 = ids.iter().map(|&j| weights[j]).sum();
            for j in ids {
                if weights[j] == 0. {
                    continue;
                }
                let dt = self.turns[packets[j].0].seconds - self.turns[a].seconds;
                let (s, c) = (0.85 * dt / 3600.).sin_cos();
                let amp = (energy[i] / high).sqrt() * weights[j] / sum;
                wave[j].0 += amp * c;
                wave[j].1 += amp * s;
            }
        }
        for (x, (re, im)) in energy.iter_mut().zip(wave) {
            let hop = high * (re * re + im * im).min(0.90);
            *x = x.max((1. - beta) * *x + beta * hop);
        }
        Ok(())
    }

    fn helmholtz(&self, f0: &[f64], valid: &[bool], sharp: f64) -> Vec<f64> {
        let alpha = 0.44 * (1. - sharp) + 0.28 * sharp;
        let mut active = vec![false; f0.len()];
        for i in top(f0, 112) {
            if !valid[i] {
                continue;
            }
            active[i] = true;
            for &(j, _) in &self.adj[i] {
                active[j] = valid[j];
            }
        }
        let mut psi: Vec<_> = f0.iter().map(|&x| (x, 0.)).collect();
        for _ in 0..4 {
            let mut next = psi.clone();
            for (i, row) in self.adj.iter().enumerate().filter(|(i, _)| active[*i]) {
                let (mut re, mut im) = ((1. - alpha) * f0[i], 0.);
                for &(j, w) in row.iter().filter(|(j, _)| active[*j]) {
                    let forward = (self.turns[j].seconds, j) > (self.turns[i].seconds, i);
                    let gain = if forward { 0.90 } else { 1.25 };
                    let (s, c) = if forward { 0.22_f64 } else { -0.22_f64 }.sin_cos();
                    re += alpha * w * gain * (c * psi[j].0 - s * psi[j].1);
                    im += alpha * w * gain * (s * psi[j].0 + c * psi[j].1);
                }
                next[i] = (1.65 * re - 0.65 * psi[i].0, 1.65 * im - 0.65 * psi[i].1);
            }
            psi = next;
        }
        psi.into_iter().map(|(re, im)| re.hypot(im)).collect()
    }

    // Dual-scale TAP: mix a global and a sparse (top-16) field. Remove
    // each site's self response before feeding either field back to it.
    fn apply_tap_onsager_echo(&self, x: &mut [f64], valid: &[bool], sharp: f64) {
        let beta = 0.82 * (1. - sharp) + 0.22 * sharp;
        let cap = 0.92 * (1. - sharp) + 0.76 * sharp;
        for _ in 0..2 {
            let high = peak(x);
            if high <= 1e-12 {
                break;
            }
            let mut sparse = vec![false; x.len()];
            for i in top(x, 16) {
                sparse[i] = true;
            }
            let weights: Vec<_> = x.iter().map(|s| (s / high).powf(1.5)).collect();
            let mut echo = vec![0.; x.len()];
            for band in [0, 2] {
                let mut bg = vec![0.; self.dim];
                let n = valid.iter().filter(|&&v| v).count().max(1) as f64;
                for (i, t) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
                    axpy_f64(&mut bg, &t.phi[band], 1. / n);
                }
                for local in [false, true] {
                    let mut field = vec![0.; self.dim];
                    let mut sum = 0.;
                    for (i, t) in self
                        .turns
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| valid[*i] && (!local || sparse[*i]))
                    {
                        axpy_f64(&mut field, &t.phi[band], weights[i]);
                        sum += weights[i];
                    }
                    axpy_f64(&mut field, &bg, -sum);
                    let norm = crate::math::norm_f64(&field).max(1e-12);
                    let offset = dot_f64(&field, &bg);
                    let bg_sq = dot_f64(&bg, &bg);
                    for (i, t) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
                        let v = &t.phi[band];
                        let reaction = if !local || sparse[i] {
                            weights[i] * (dot_f64(v, v) - 2. * dot_f64(v, &bg) + bg_sq)
                        } else {
                            0.
                        };
                        let sim = (dot_f64(&field, v) - offset - reaction) / norm;
                        echo[i] += 0.25 * (sim - 0.08).max(0.).powf(1.2);
                    }
                }
            }
            scale(&mut echo);
            for (v, e) in x.iter_mut().zip(echo) {
                *v = v.max((*v + beta * high * e).min(cap * high));
            }
        }
    }

    fn session_macro(&self, x: &mut [f64], valid: &[bool], sharp: f64) {
        let mut sessions = vec![(0., 0.); x.len()];
        for (i, t) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
            let log = (t.packets().len() as f64).ln();
            let w = (-0.5 * log * log).exp();
            sessions[t.session].0 += w * x[i];
            sessions[t.session].1 += w;
        }
        let beta = 0.25 * (1. - sharp) + 0.05 * sharp;
        let high = peak(x);
        for (i, t) in self.turns.iter().enumerate().filter(|(i, _)| valid[*i]) {
            let (sum, weight) = sessions[t.session];
            let macro_energy = sum / weight.max(1e-12);
            x[i] = x[i].max((x[i] + beta * macro_energy).min(0.92 * high));
        }
    }

    fn dipole(&self, x: &mut [f64], uv: &[f64], valid: &[bool], sharp: f64) {
        let broad = 1. - sharp;
        let back = 0.92 * broad + 0.85 * sharp;
        let forward = 0.88 * broad + 0.30 * sharp;
        let echo = 0.72 * broad + 0.15 * sharp;
        let high = peak(x).max(1e-12);
        let before = x.to_vec();
        for &(a, b) in &self.pairs {
            if !valid[a] || !valid[b] {
                continue;
            }
            let ratio = self.turns[b].packets().len() as f64 / self.turns[a].packets().len() as f64;
            let w = 1. / (1. + ratio.powf(-1.2));
            let gate = 0.38 + 0.62 * before[b] / high;
            let lift = |j: usize| before[j].max(echo * uv[j] * high);
            x[a] = x[a].max((before[a] + w * back * lift(b)).min(0.94 * high));
            x[b] = x[b].max((before[b] + (1. - w) * forward * gate * lift(a)).min(0.94 * high));
        }
    }

    pub(super) fn propagate(
        &self,
        initial: Vec<f64>,
        uv: &[f64],
        sharp: f64,
        valid: &[bool],
        check: Check<'_>,
    ) -> Work<Vec<f64>> {
        check()?;
        let mut x = self.helmholtz(&initial, valid, sharp);
        check()?;
        self.apply_tap_onsager_echo(&mut x, valid, sharp);
        self.session_macro(&mut x, valid, sharp);
        self.dipole(&mut x, uv, valid, sharp);
        Ok(x)
    }
}
