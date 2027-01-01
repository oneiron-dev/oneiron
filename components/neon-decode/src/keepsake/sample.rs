// SPDX-License-Identifier: Apache-2.0
//! Keepsake request parameters are strict. Evaluation accepts nullable fields.
use crate::{
    eval::{Mt, SamplerParams},
    Result,
};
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
        Self {
            model: String::new(),
            temperature: 0.,
            top_k: 0,
            top_p: 1.,
            min_p: 0.,
            max_tokens: 1,
            return_token_ids: false,
            seed: 0,
        }
    }
}

impl Params {
    pub fn read_for(value: Option<&Value>, model: &str, handle: Option<&str>) -> Result<Self> {
        let Some(v) = value else { return Ok(Self::default()) };
        let p: Self = serde_json::from_value(v.clone()).map_err(|_| "invalid_request")?;
        let model_ok = v.get("model").is_none() || p.model == model || handle.is_some_and(|h| p.model == h);
        if !v.is_object()
            || !model_ok
            || p.max_tokens == 0
            || p.min_p != 0.
            || !p.temperature.is_finite()
            || p.temperature < 0.
            || !(p.top_p > 0. && p.top_p <= 1.)
        {
            return Err("invalid_request".into());
        }
        Ok(p)
    }

    pub fn pick(&self, logits: &[f32], rng: &mut Mt) -> Result<u32> {
        SamplerParams { temperature: self.temperature, top_k: self.top_k, top_p: self.top_p, seed: self.seed }
            .pick(logits, rng)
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
