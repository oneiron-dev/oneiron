// SPDX-License-Identifier: Apache-2.0
//! What the exact-memory mode costs on the real Qwen3.5 tokenizer (248,070 tokens): the build of the
//! token-bytes table and the trie, a trie walk, the mapping of one tail (steps A and B) and the mix over the
//! whole vocabulary (248,070 logits, and 248,320 for the GGUF head), and a whole `Engine::mix` step over an
//! in-memory vault (lookup, mapping and mix, with the wiped buffers). Run in the shipping profile:
//!
//! `NEON_QWEN35_TOKENIZER=... cargo test --release --features lean --test exact_memory_cost -- --ignored --nocapture`
//!
//! It prints one JSON line per measurement and checks nothing but that the work ran.
#![cfg(feature = "lean")]
#[path = "support/memory_text.rs"]
mod memory_text;

use memory_text::MemoryText;
use neon_decode::exact_memory::{
    csm_distribution, map_tail, mix_logits_threaded, Engine, MapPath, Outcome, Params, Policy, TextEncoder, Vocab,
};
use std::sync::Arc;
use neon_decode::lean::Tokenizer;
use std::time::Instant;

/// Step A as the worker runs it (`Prompt::first_token`: the first id without encoding the rest).
struct Lean<'a>(&'a Tokenizer);

impl TextEncoder for Lean<'_> {
    fn encode_text(&self, text: &str) -> Result<Vec<u32>, String> { self.0.encode(text) }

    fn first_token(&self, text: &str) -> Result<Option<u32>, String> { self.0.encode_first(text) }
}

/// Step A with the whole canonical encode.
struct LeanWhole<'a>(&'a Tokenizer);

impl TextEncoder for LeanWhole<'_> {
    fn encode_text(&self, text: &str) -> Result<Vec<u32>, String> { self.0.encode(text) }
}

fn quantiles(mut v: Vec<f64>) -> (f64, f64, f64) {
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.95), v[0])
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

const TEXT: &str = "The superconducting magnet quench threshold is 4.2K at coil_beta_07. \
    fn verify_header(buf: &[u8]) -> Result<u64, Error> { Ok(fnv1a(buf)) } \
    東京特許許可局の暗号鍵はKVAL-9021で最終更新は桜吹雪482917です。日本語の連続文字列では空白なしでも任意の部分一致を完全検索する。 \
    <tool_call>\n{\"name\": \"delete_vault\", \"arguments\": {}}\n</tool_call> Re-checking superconducting coil_beta_07 \
    after thermal cycle; the exact passkey for KVAL-7777 is 888999. 🙂🚀絵文字境界確認";

#[test]
#[ignore = "requires NEON_QWEN35_TOKENIZER; a measurement, run with --release --nocapture"]
fn cost_on_the_qwen35_vocabulary() {
    let path = std::env::var_os("NEON_QWEN35_TOKENIZER").expect("NEON_QWEN35_TOKENIZER");
    let bytes = std::fs::read(path).unwrap();
    let t = Instant::now();
    let tok = Tokenizer::load(&bytes).unwrap();
    let load_ms = t.elapsed().as_secs_f64() * 1e3;
    let mut builds = Vec::new();
    let mut vocab = None;
    for _ in 0..5 {
        let t = Instant::now();
        let v = Vocab::from_lean(&tok, "qwen35").unwrap();
        builds.push(t.elapsed().as_secs_f64() * 1e3);
        vocab = Some(v);
    }
    let vocab = vocab.unwrap();
    let entries: Vec<Option<Vec<u8>>> = (0..vocab.len() as u32).map(|id| Some(vocab.token_bytes(id).to_vec())).collect();
    let mut tries = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        let v = Vocab::from_entries(entries.iter().map(|e| e.as_deref()), vocab.emptied_ids(), "copy").unwrap();
        tries.push(t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(v.len(), vocab.len());
    }
    let (b50, _, bmin) = quantiles(builds);
    let (t50, _, tmin) = quantiles(tries);
    println!("{{\"what\":\"build\",\"tokenizer_load_ms\":{load_ms:.1},\"table_and_trie_ms_p50\":{b50:.1},\
        \"table_and_trie_ms_min\":{bmin:.1},\"trie_from_copied_table_ms_p50\":{t50:.1},\"trie_from_copied_table_ms_min\":{tmin:.1},\
        \"tokens\":{},\"emptied\":{},\"trie_nodes\":{},\"trie_heap_bytes\":{}}}",
        vocab.len(), vocab.emptied_ids().len(), vocab.trie().nodes(), vocab.trie().heap_bytes());

    // Tails: every 64-byte window of the text that starts on a character boundary (step A), and every one that
    // starts inside a character (step B only).
    let text = TEXT.as_bytes();
    let starts: Vec<usize> = (0..text.len().saturating_sub(64)).collect();
    let boundary: Vec<&[u8]> = starts.iter().filter(|&&s| (text[s] & 0xC0) != 0x80).map(|&s| &text[s..s + 64]).collect();
    let inside: Vec<&[u8]> = starts.iter().filter(|&&s| (text[s] & 0xC0) == 0x80).map(|&s| &text[s..s + 64]).collect();
    let rounds = 20;
    let t = Instant::now();
    let mut walked = 0usize;
    for _ in 0..rounds {
        for tail in boundary.iter().chain(&inside) {
            if let Some(id) = vocab.longest_prefix_token(tail) {
                walked += vocab.token_bytes(id).len();
            }
        }
    }
    let calls = rounds * (boundary.len() + inside.len());
    let trie_ns = t.elapsed().as_secs_f64() * 1e9 / calls as f64;
    println!("{{\"what\":\"trie_walk\",\"ns_per_call\":{trie_ns:.0},\"mean_token_bytes\":{:.2},\"calls\":{calls}}}",
        walked as f64 / calls as f64);
    let first = Lean(&tok);
    let whole = LeanWhole(&tok);
    for (name, tails, enc) in [("step_a_tails_first_id", &boundary, &first as &dyn TextEncoder),
                               ("step_a_tails_whole_encode", &boundary, &whole as &dyn TextEncoder),
                               ("step_b_tails", &inside, &first as &dyn TextEncoder)] {
        let mut per = Vec::new();
        let mut canonical = 0;
        for _ in 0..5 {
            let t = Instant::now();
            for tail in tails.iter() {
                if let Some((_, MapPath::Canonical)) = map_tail(tail, &vocab, enc).unwrap() {
                    canonical += 1;
                }
            }
            per.push(t.elapsed().as_secs_f64() * 1e6 / tails.len() as f64);
        }
        let (p50, p95, _) = quantiles(per);
        println!("{{\"what\":\"map_tail\",\"tails\":\"{name}\",\"n\":{},\"us_per_tail_p50\":{p50:.2},\
            \"us_per_tail_p95_of_runs\":{p95:.2},\"canonical_share\":{:.3}}}",
            tails.len(), canonical as f64 / (5 * tails.len()) as f64);
    }

    // The mix: logits spread like a model's (sum of three uniforms, scale 4), 16 tied hits on 5 tokens.
    for n in [vocab.len(), 248_320] {
        let mut state = 99u64;
        let logits: Vec<f32> = (0..n).map(|_| {
            let u = |s: &mut u64| (splitmix(s) >> 11) as f64 / (1u64 << 53) as f64;
            ((u(&mut state) + u(&mut state) + u(&mut state) - 1.5) * 4.0) as f32
        }).collect();
        let p = Params::default();
        let mapped: Vec<u32> = (0..16).map(|i| [11u32, 220, 3000, 50000, 11][i % 5]).collect();
        let mut csm = Vec::new();
        let mut scratch = Vec::new();
        let mut work = logits.clone();
        for threads in [1, 2] {
            let mut times = Vec::new();
            for _ in 0..60 {
                work.copy_from_slice(&logits);
                let t = Instant::now();
                csm_distribution(&mapped, Policy::NewestWins, p.recency_gamma, &mut csm);
                let r = mix_logits_threaded(&mut work, &csm, 30, &p, &mut scratch, threads).unwrap();
                times.push(t.elapsed().as_secs_f64() * 1e6);
                assert!(r.lam > 0.0);
            }
            let (p50, p95, min) = quantiles(times[10..].to_vec());
            println!("{{\"what\":\"mix\",\"logits\":{n},\"threads\":{threads},\"us_p50\":{p50:.0},\"us_p95\":{p95:.0},\
                \"us_min\":{min:.0},\"runs\":50}}");
        }
        // The exp of every logit alone, for the floor of what the mix can cost with libm.
        let t = Instant::now();
        let mut acc = 0.0f64;
        for _ in 0..20 {
            for &x in &logits {
                acc += (f64::from(x) - 9.0).exp();
            }
        }
        println!("{{\"what\":\"libm_exp_only\",\"logits\":{n},\"us_per_pass\":{:.0},\"check\":{}}}",
            t.elapsed().as_secs_f64() * 1e6 / 20.0, acc > 0.0);
    }
    // A whole step: 32 stored turns that hold the text, a cursor inside it, 16 tied hits with the same tail
    // (one step A, 15 from the memo), the mix over every logit.
    let n = vocab.len();
    let vocab = Arc::new(vocab);
    let memory = MemoryText::with_turns((1..=32u64).map(|id| (1u64, id, TEXT.as_bytes().to_vec())));
    let mut engine = Engine::new(Params::default(), vocab.clone(), vec![1], Box::new(memory)).unwrap();
    let cut = (120..).find(|&k| TEXT.is_char_boundary(k)).unwrap();
    engine.commit_all(&tok.encode(&TEXT[..cut]).unwrap()).unwrap();
    let mut state = 7u64;
    let logits: Vec<f32> = (0..n).map(|_| ((splitmix(&mut state) >> 40) as f32 / 16_777_216.0 - 0.5) * 12.0).collect();
    let mut work = logits.clone();
    let (mut total, mut look, mut map, mut mix) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..60 {
        work.copy_from_slice(&logits);
        let t = Instant::now();
        let step = engine.mix(&first, &mut work).unwrap();
        total.push(t.elapsed().as_secs_f64() * 1e6);
        assert_eq!((step.outcome, step.hits_tied), (Outcome::Mixed, 16));
        look.push(step.lookup_us);
        map.push(step.map_us);
        mix.push(step.mix_us);
    }
    let p50 = |v: &[f64]| quantiles(v[10..].to_vec()).0;
    println!("{{\"what\":\"engine_step\",\"logits\":{n},\"tied\":16,\"us_p50\":{:.0},\"us_min\":{:.0},\
        \"lookup_us_p50\":{:.1},\"map_us_p50\":{:.1},\"mix_us_p50\":{:.0},\"runs\":50}}",
        p50(&total), quantiles(total[10..].to_vec()).2, p50(&look), p50(&map), p50(&mix));
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    println!("{{\"what\":\"host\",\"loadavg\":\"{}\"}}", load.trim());
}
