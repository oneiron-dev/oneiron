// SPDX-License-Identifier: Apache-2.0
//! The mix (rule page 4.5) against vectors the Wonder company's own reference made:
//! `tests/fixtures/exact_memory/mix_reference_vectors.json`, written by `make_mix_reference_vectors.py` beside
//! it from `csm8_runtime_modes.py` (the weights of `query_cursor_next_token_from_text` and
//! `mix_logits_text_rule_numpy`). The logits are regenerated here bit for bit; p_csm, lam and the SHA-256 of
//! the f32 output must be equal.
use neon_decode::exact_memory::{csm_distribution, mix_logits, Params};
use serde_json::Value;

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Python's `float.hex()` back to the f64 it names.
fn from_hex(s: &str) -> f64 {
    let (sign, s) = match s.strip_prefix('-') { Some(rest) => (-1.0, rest), None => (1.0, s) };
    let s = s.strip_prefix("0x").unwrap();
    let (mantissa, exp) = s.split_once('p').unwrap();
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut bits: u64 = u64::from_str_radix(int, 16).unwrap();
    for c in frac.chars() {
        bits = bits * 16 + c.to_digit(16).unwrap() as u64;
    }
    let exp: i32 = exp.parse().unwrap();
    sign * bits as f64 * 2f64.powi(exp - 4 * frac.len() as i32)
}

pub(super) fn mix_matches_the_reference_vectors() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/exact_memory/mix_reference_vectors.json");
    let doc: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let cases = doc["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 8);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let n = c["n"].as_u64().unwrap() as usize;
        let k = c["k"].as_i64().unwrap() as i32;
        let mut state = c["seed"].as_u64().unwrap();
        let mut logits: Vec<f32> = (0..n).map(|_| {
            let x = splitmix(&mut state);
            (((x >> 40) as i64 - (1 << 23)) as f64 * 2f64.powi(-k)) as f32
        }).collect();
        if let Some(m) = c["mask"].as_u64() {
            logits[m as usize] = f32::NEG_INFINITY;
        }
        if let Some(peak) = c["peak"].as_f64() {
            logits[n / 2] = peak as f32;
        }
        let p = Params::from_json(Some(&c["params"])).unwrap();
        let mapped: Vec<u32> = c["mapped"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
        let mut csm = Vec::new();
        csm_distribution(&mapped, p.policy, p.recency_gamma, &mut csm);
        let want: Vec<(u32, f64)> = c["probs"].as_array().unwrap().iter()
            .map(|e| (e[0].as_u64().unwrap() as u32, from_hex(e[1].as_str().unwrap()))).collect();
        assert_eq!(csm.len(), want.len(), "{name}");
        for (got, want) in csm.iter().zip(&want) {
            assert_eq!((got.0, got.1.to_bits()), (want.0, want.1.to_bits()), "{name}: p_csm");
        }
        let l_max = c["l_max"].as_u64().unwrap() as u32;
        let r = mix_logits(&mut logits, &csm, l_max, &p, &mut Vec::new()).unwrap();
        assert_eq!(r.lam.to_bits(), from_hex(c["lam"].as_str().unwrap()).to_bits(), "{name}: lam");
        let head: Vec<u64> = logits[..n.min(8)].iter().map(|x| u64::from(x.to_bits())).collect();
        let want_head: Vec<u64> = c["out_head_bits"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!(head, want_head, "{name}: first outputs");
        let bytes: Vec<u8> = logits.iter().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(neon_decode::sha256(&bytes), c["out_sha256"].as_str().unwrap(), "{name}: all outputs");
    }
}

pub(super) fn hex_floats_read_back() {
    assert_eq!(from_hex("0x1.0000000000000p+0"), 1.0);
    assert_eq!(from_hex("0x1.8p-1"), 0.75);
    assert_eq!(from_hex("-0x1.4p+3"), -10.0);
    assert_eq!(from_hex("0x1.f47ae147aca37p-5").to_bits(), 0x3FAF47AE147ACA37);
}
