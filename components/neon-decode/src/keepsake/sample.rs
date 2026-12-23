// SPDX-License-Identifier: Apache-2.0
//! MT19937, seeded with the low 32 bits. As in libstdc++'s
//! generate_canonical<double,53>, the first word is the LOW word of the
//! fraction; the second is the high word. No process-global state.
use crate::{backend, Result};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Params {
    model: String,
    temperature: f64,
    top_k: u64,
    top_p: f64,
    min_p: f64,
    pub max_tokens: usize,
    pub return_token_ids: bool,
    pub seed: u64,
}

impl Default for Params {
    fn default() -> Self {
        Self { model: String::new(), temperature: 0., top_k: 0, top_p: 1., min_p: 0.,
               max_tokens: 1, return_token_ids: false, seed: 0 }
    }
}

impl Params {
    pub fn read_for(value: Option<&Value>, model: &str, handle: Option<&str>) -> Result<Self> {
        let Some(v) = value else { return Ok(Self::default()) };
        let p: Self = serde_json::from_value(v.clone()).map_err(|_| "invalid_request")?;
        let model_ok = v.get("model").is_none()
            || p.model == model
            || handle.is_some_and(|h| p.model == h);
        if !v.is_object() || !model_ok
            || p.max_tokens == 0 || p.min_p != 0. || !p.temperature.is_finite()
            || p.temperature < 0. || !(p.top_p > 0. && p.top_p <= 1.) {
            return Err("invalid_request".into());
        }
        Ok(p)
    }

    pub fn pick(&self, logits: &[f32], rng: &mut Mt) -> Result<u32> {
        let best = backend::greedy(logits)?;
        if self.temperature == 0. { return Ok(best.id); }
        let mut ids: Vec<_> = (0..logits.len()).collect();
        // greedy checked all logits for NaN and +inf. partial_cmp treats +/-0 alike.
        ids.sort_unstable_by(|&a,&b| logits[b].partial_cmp(&logits[a]).unwrap().then(a.cmp(&b)));
        if self.top_k != 0 { ids.truncate(self.top_k as usize); }
        let max = f64::from(logits[ids[0]]);
        let weight = |i: usize, t: f64| ((f64::from(logits[i]) - max) / t).exp();
        if self.top_p < 1. {
            let threshold = self.top_p * ids.iter().map(|&i| weight(i,1.)).sum::<f64>();
            let mut cumulative = 0.;
            if let Some(end) = ids.iter().position(|&i| {
                cumulative += weight(i,1.);
                cumulative >= threshold
            }) { ids.truncate(end+1); }
        }
        let total = ids.iter().map(|&i| weight(i,self.temperature)).sum::<f64>();
        let mut draw = rng.unit() * total;
        for &i in &ids {
            draw -= weight(i,self.temperature);
            if draw < 0. { return Ok(i as u32); }
        }
        Ok(*ids.last().unwrap() as u32) // rounding at the upper endpoint
    }
}

pub(super) struct Mt { words: [u32;624], index: usize }
impl Mt {
    pub fn new(seed: u64) -> Self {
        let mut words = [0;624];
        words[0] = seed as u32;
        for i in 1..624 {
            let x = words[i-1];
            words[i] = 1812433253u32.wrapping_mul(x ^ (x >> 30)).wrapping_add(i as u32);
        }
        Self { words, index: 624 }
    }
    fn word(&mut self) -> u32 {
        if self.index == 624 {
            for i in 0..624 {
                let x = self.words[i] & 0x80000000 | self.words[(i+1)%624] & 0x7fffffff;
                self.words[i] = self.words[(i+397)%624] ^ (x >> 1)
                    ^ if x & 1 == 1 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut x = self.words[self.index];
        self.index += 1;
        x ^= x >> 11;
        x ^= (x << 7) & 0x9d2c5680;
        x ^= (x << 15) & 0xefc60000;
        x ^ (x >> 18)
    }
    fn unit(&mut self) -> f64 {
        let low = u64::from(self.word());
        let bits = low | (u64::from(self.word()) << 32);
        (bits as f64 / 18446744073709551616.).min(1. - f64::EPSILON/2.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_mt_and_sampler_order() {
        let mut r = Mt::new(5489);
        assert_eq!([r.word(),r.word(),r.word()],[3499211612,581869302,3890346734]);
        let mut p = Params { temperature: 1e6, top_p: 0.75, ..Params::default() };
        for _ in 0..100 {
            // Top token exceeds 0.75 *before* temperature, not afterwards.
            assert_eq!(p.pick(&[0.,2.],&mut r).unwrap(),1);
        }
        p.top_p = 1.;
        p.top_k = 2;
        let mut seen = [false;2];
        for _ in 0..100 { seen[p.pick(&[0.,-0.,0.],&mut r).unwrap() as usize] = true; }
        assert_eq!(seen,[true,true]);
        p.top_p = 0.5;
        assert_eq!(p.pick(&[1.,1.,1.],&mut r).unwrap(),0);
    }
}
