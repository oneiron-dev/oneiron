//! Gate 1: `lean` against `hf` on a pinned corpus plus a seeded edge
//! generator (`lean_vs_hf_corpus_gate`, run under `--features lean,hf`).
//!
//! The fixture is `tests/fixtures/corpus.json` (embedded with
//! `include_str!`). The Python mirror in `oracle/corpus.py` implements the
//! identical generator (spec_generator_v1 there), so both sides feed the
//! encoders exactly the same strings in the same order and count:
//!
//! * added tokens come from the tokenizer dict, sorted by (id, content)
//!   and de-duplicated by content, falling back to the fixture
//!   `atoms.fallback_added` list when a tokenizer has none;
//! * the PRNG is SplitMix64 seeded per tokenizer name from the fixture,
//!   `pick(n) = next_u64() % n`, all arithmetic wrapping in u64;
//! * output order is the pinned strings (fixture order) followed by
//!   `generator.generated_per_tokenizer` generated strings, category
//!   `i % 10` for generated index `i`, added tokens picked round-robin
//!   by `i / 10` with no PRNG draw, and every category drawing all of
//!   its atoms (mode last) before assembling its string. Finally test every
//!   added token inside each of the fixed two-sided contexts.
//!
//! The gate fails, never skips, on a missing asset: set
//! `NEON_QWEN3_TOKENIZER`, `NEON_QWEN35_TOKENIZER` and
//! `NEON_GEMMA4_TOKENIZER` to the pinned `tokenizer.json` files. Each
//! file is verified by exact SHA-256 (fixture `tokenizers` section)
//! before either encoder loads it. On any encode error or id mismatch
//! the gate panics with the tokenizer name, string index, the exact
//! string (Debug-escaped), and both id vectors.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

const CORPUS_JSON: &str = include_str!("fixtures/corpus.json");

#[cfg(all(feature = "lean", feature = "hf"))]
const NAMES: [&str; 3] = ["qwen3", "qwen35", "gemma4"];

struct Fixture {
    pinned: Vec<String>,
    words: Vec<String>,
    whitespace: Vec<String>,
    punctuation: Vec<String>,
    contractions: Vec<String>,
    combining: Vec<String>,
    digits: Vec<String>,
    scripts: Vec<String>,
    fallback_added: Vec<String>,
    prefix_ctx: Vec<String>,
    suffix_ctx: Vec<String>,
    around_each: Vec<String>,
    generated_per_tokenizer: usize,
    seeds: HashMap<String, u64>,
    pins: Value,
}

fn str_list(value: &Value, what: &str) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("corpus.json: {what} must be an array"))
        .iter()
        .map(|item| {
            item.as_str()
                .unwrap_or_else(|| panic!("corpus.json: {what} entries must be strings"))
                .to_string()
        })
        .collect()
}

fn field<'a>(obj: &'a Value, key: &str) -> &'a Value {
    obj.get(key)
        .unwrap_or_else(|| panic!("corpus.json: missing field {key:?}"))
}

fn load_fixture() -> Fixture {
    let root: Value =
        serde_json::from_str(CORPUS_JSON).expect("corpus.json must be valid JSON");
    let pinned_obj = field(&root, "pinned");
    let mut pinned = Vec::new();
    for category in str_list(field(&root, "pinned_order"), "pinned_order") {
        pinned.extend(str_list(
            field(pinned_obj, &category),
            "pinned category",
        ));
    }
    let atoms = field(&root, "atoms");
    let contexts = field(&root, "contexts");
    let generator = field(&root, "generator");
    let generated = field(generator, "generated_per_tokenizer")
        .as_u64()
        .expect("corpus.json: generated_per_tokenizer must be a number");
    let mut seeds = HashMap::new();
    for (name, raw) in field(generator, "seeds")
        .as_object()
        .expect("corpus.json: seeds must be an object")
    {
        let text = raw
            .as_str()
            .expect("corpus.json: seed values must be hex strings");
        let digits = text.strip_prefix("0x").unwrap_or(text);
        seeds.insert(
            name.clone(),
            u64::from_str_radix(digits, 16).expect("corpus.json: seed must be hex"),
        );
    }
    Fixture {
        pinned,
        words: str_list(field(atoms, "words"), "atoms.words"),
        whitespace: str_list(field(atoms, "whitespace"), "atoms.whitespace"),
        punctuation: str_list(field(atoms, "punctuation"), "atoms.punctuation"),
        contractions: str_list(field(atoms, "contractions"), "atoms.contractions"),
        combining: str_list(field(atoms, "combining"), "atoms.combining"),
        digits: str_list(field(atoms, "digits"), "atoms.digits"),
        scripts: str_list(field(atoms, "scripts"), "atoms.scripts"),
        fallback_added: str_list(field(atoms, "fallback_added"), "atoms.fallback_added"),
        prefix_ctx: str_list(field(contexts, "prefix"), "contexts.prefix"),
        suffix_ctx: str_list(field(contexts, "suffix"), "contexts.suffix"),
        generated_per_tokenizer: usize::try_from(generated)
            .expect("corpus.json: generated_per_tokenizer out of range"),
        seeds,
        pins: root["tokenizers"].clone(),
        around_each: str_list(field(contexts, "around_each"), "contexts.around_each"),
    }
}

/// SplitMix64, exactly as in `oracle/corpus.py` (spec_generator_v1).
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick_index(&mut self, n: usize) -> usize {
        assert!(n > 0, "pick_index needs n > 0");
        (self.next_u64() % n as u64) as usize
    }
}

fn pick<'a>(rng: &mut SplitMix64, pool: &'a [String]) -> &'a str {
    &pool[rng.pick_index(pool.len())]
}

/// Contents of `added_tokens`, sorted by (id, content) and de-duplicated
/// by content. Tokenizer ids are non-negative, as in every real
/// `tokenizer.json`, so the Python (arbitrary precision) and Rust (u64)
/// orderings agree.
fn added_contents(tokenizer_json: &Value) -> Vec<String> {
    let mut entries: Vec<(u64, String)> = Vec::new();
    if let Some(tokens) = tokenizer_json.get("added_tokens").and_then(Value::as_array) {
        for tok in tokens {
            let id = tok
                .get("id")
                .and_then(Value::as_u64)
                .expect("tokenizer.json: added token id must be a non-negative integer");
            let content = tok
                .get("content")
                .and_then(Value::as_str)
                .expect("tokenizer.json: added token content must be a string")
                .to_string();
            entries.push((id, content));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_id, content) in entries {
        if seen.insert(content.clone()) {
            out.push(content);
        }
    }
    out
}

fn generated_strings(name: &str, added: &[String], fx: &Fixture) -> Vec<String> {
    let seed = fx
        .seeds
        .get(name)
        .unwrap_or_else(|| panic!("corpus.json: no seed for tokenizer {name:?}"));
    let effective: Vec<String> = if added.is_empty() {
        fx.fallback_added.clone()
    } else {
        added.to_vec()
    };
    // Atom pool order is part of spec_generator_v1 (category 6).
    let mut pool: Vec<String> = Vec::new();
    pool.extend(fx.words.iter().cloned());
    pool.extend(fx.whitespace.iter().cloned());
    pool.extend(fx.punctuation.iter().cloned());
    pool.extend(fx.contractions.iter().cloned());
    pool.extend(fx.combining.iter().cloned());
    pool.extend(fx.digits.iter().cloned());
    pool.extend(fx.scripts.iter().cloned());
    pool.extend(fx.prefix_ctx.iter().cloned());
    pool.extend(fx.suffix_ctx.iter().cloned());
    pool.extend(effective.iter().cloned());

    let mut rng = SplitMix64 { state: *seed };
    let mut out = Vec::with_capacity(fx.generated_per_tokenizer);
    for i in 0..fx.generated_per_tokenizer {
        let cat = i % 10;
        let rnd = i / 10;
        let s: String = match cat {
            0 => {
                let ws1 = pick(&mut rng, &fx.whitespace);
                let w1 = pick(&mut rng, &fx.words);
                let ws2 = pick(&mut rng, &fx.whitespace);
                let w2 = pick(&mut rng, &fx.words);
                let ws3 = pick(&mut rng, &fx.whitespace);
                format!("{ws1}{w1}{ws2}{w2}{ws3}")
            }
            1 => {
                let d1 = pick(&mut rng, &fx.digits);
                let d2 = pick(&mut rng, &fx.digits);
                let w1 = pick(&mut rng, &fx.words);
                let p1 = pick(&mut rng, &fx.punctuation);
                let ws1 = pick(&mut rng, &fx.whitespace);
                let mode = rng.pick_index(4);
                match mode {
                    0 => format!("{d1}{ws1}{w1}{p1}"),
                    1 => format!("{w1}{ws1}{d1}{d2}{p1}"),
                    2 => format!("{d1}{p1}{ws1}{w1}"),
                    _ => format!("{w1}{d1}{ws1}{d2}"),
                }
            }
            2 => {
                let base = pick(&mut rng, &fx.words);
                let c1 = pick(&mut rng, &fx.contractions);
                let c2 = pick(&mut rng, &fx.contractions);
                let w2 = pick(&mut rng, &fx.words);
                let ws1 = pick(&mut rng, &fx.whitespace);
                let mode = rng.pick_index(4);
                match mode {
                    0 => format!("{base}{c1}"),
                    1 => format!("{base}{c1}{ws1}{w2}{c2}"),
                    2 => format!("{c1}{w2}"),
                    _ => format!("{w2}{c1}{c2}"),
                }
            }
            3 => {
                let m1 = pick(&mut rng, &fx.combining);
                let m2 = pick(&mut rng, &fx.combining);
                let s1 = pick(&mut rng, &fx.scripts);
                let w1 = pick(&mut rng, &fx.words);
                let ws1 = pick(&mut rng, &fx.whitespace);
                let mode = rng.pick_index(4);
                match mode {
                    0 => format!("{m1}{ws1}{m2}"),
                    1 => format!("{s1}{m1}{w1}"),
                    2 => format!("{m1}{m2}{ws1}{s1}"),
                    _ => format!("{w1}{m1}{ws1}{m2}{s1}"),
                }
            }
            4 => {
                let tok = &effective[rnd % effective.len()];
                let tok2 = &effective[(rnd + 1) % effective.len()];
                let pre = pick(&mut rng, &fx.prefix_ctx);
                let suf = pick(&mut rng, &fx.suffix_ctx);
                let pre2 = pick(&mut rng, &fx.prefix_ctx);
                let suf2 = pick(&mut rng, &fx.suffix_ctx);
                let mode = rng.pick_index(5);
                match mode {
                    0 => format!("{pre}{tok}{suf}"),
                    1 => format!("{pre}{tok}{tok2}{suf}"),
                    2 => format!("{pre2}{tok}{suf2}"),
                    3 => format!("{tok}{suf}"),
                    _ => format!("{pre}{tok}"),
                }
            }
            5 => {
                let tok = &effective[rnd % effective.len()];
                let tok2 = &effective[(rnd + 1) % effective.len()];
                let chars: Vec<char> = tok.chars().collect();
                let k = 1 + rng.pick_index(chars.len());
                let pre = pick(&mut rng, &fx.prefix_ctx);
                let suf = pick(&mut rng, &fx.suffix_ctx);
                let mode = rng.pick_index(4);
                let piece_prefix: String = chars[..k].iter().collect();
                let piece_suffix: String = chars[k..].iter().collect();
                match mode {
                    0 => format!("{pre}{piece_prefix}{suf}"),
                    1 => format!("{pre}{piece_prefix}{tok}{suf}"),
                    2 => format!("{pre}{piece_suffix}{suf}"),
                    _ => format!("{piece_prefix}{tok2}{suf}"),
                }
            }
            6 => {
                let n = 2 + rng.pick_index(5);
                let mut text = String::new();
                for _ in 0..n {
                    text.push_str(pick(&mut rng, &pool));
                }
                text
            }
            7 => {
                let ws1 = pick(&mut rng, &fx.whitespace);
                let p1 = pick(&mut rng, &fx.punctuation);
                let w1 = pick(&mut rng, &fx.words);
                let ws2 = pick(&mut rng, &fx.whitespace);
                let p2 = pick(&mut rng, &fx.punctuation);
                let mode = rng.pick_index(4);
                match mode {
                    0 => format!("{w1}{ws1}"),
                    1 => format!("{ws1}{p1}{ws2}{w1}{p2}{ws2}"),
                    2 => format!("{p1}{ws1}{p2}"),
                    _ => format!("{ws1}{ws2}{w1}{ws1}{p1}"),
                }
            }
            8 => {
                let s1 = pick(&mut rng, &fx.scripts);
                let s2 = pick(&mut rng, &fx.scripts);
                let m1 = pick(&mut rng, &fx.combining);
                let m2 = pick(&mut rng, &fx.combining);
                let w1 = pick(&mut rng, &fx.words);
                let ws1 = pick(&mut rng, &fx.whitespace);
                let mode = rng.pick_index(4);
                match mode {
                    0 => format!("{s1}{ws1}{s2}{m1}"),
                    1 => format!("{m1}{s1}{ws1}{m2}"),
                    2 => format!("{w1}{s1}{m1}{ws1}{s2}"),
                    _ => format!("{s2}{m2}{s1}"),
                }
            }
            _ => {
                let w1 = pick(&mut rng, &fx.words);
                let d1 = pick(&mut rng, &fx.digits);
                let p1 = pick(&mut rng, &fx.punctuation);
                let c1 = pick(&mut rng, &fx.contractions);
                let ws1 = pick(&mut rng, &fx.whitespace);
                let m1 = pick(&mut rng, &fx.combining);
                let mode = rng.pick_index(4);
                match mode {
                    0 => format!("{w1}{p1}{d1}{ws1}{c1}"),
                    1 => format!("{p1}{w1}{ws1}{d1}{p1}{m1}"),
                    2 => format!("{d1}{c1}{w1}{p1}"),
                    _ => format!("{w1}{ws1}{p1}{d1}{ws1}{w1}{c1}"),
                }
            }
        };
        out.push(s);
    }
    out
}

fn all_strings(name: &str, tokenizer_json: &Value, fx: &Fixture) -> Vec<String> {
    let mut all = fx.pinned.clone();
    let added = added_contents(tokenizer_json);
    all.extend(generated_strings(name, &added, fx));
    for token in added {
        for ctx in &fx.around_each { all.push(format!("{ctx}{token}{ctx}")); }
    }
    all
}

/// SHA-256 over each string as UTF-8 bytes followed by one 0x00 byte,
/// exactly as `strings_sha256` in `oracle/corpus.py`.
#[cfg(all(feature = "lean", feature = "hf"))]
fn strings_sha256(all: &[String]) -> String {
    let mut buf = Vec::new();
    for s in all {
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }
    neon_decode::sha256(&buf)
}

/// Always-on checks: fixture shape, exact generated count, determinism,
/// added-token coverage, and the empty-added fallback. These need no
/// tokenizer assets and run under every feature combination.
#[test]
fn generator_is_deterministic_with_exact_counts() {
    let fx = load_fixture();
    assert!(!fx.pinned.is_empty(), "pinned corpus must not be empty");
    assert!(
        fx.generated_per_tokenizer >= 1500,
        "generated_per_tokenizer {} < 1500",
        fx.generated_per_tokenizer
    );
    let synthetic = serde_json::json!({
        "added_tokens": [
            {"id": 2, "content": "<|im_end|>"},
            {"id": 1, "content": "<|im_start|>"}
        ]
    });
    for name in ["qwen3", "qwen35", "gemma4"] {
        let first = generated_strings(name, &added_contents(&synthetic), &fx);
        let second = generated_strings(name, &added_contents(&synthetic), &fx);
        assert_eq!(first, second, "{name}: generator must be deterministic");
        assert_eq!(first.len(), fx.generated_per_tokenizer, "{name}: count");
        let all = all_strings(name, &synthetic, &fx);
        assert_eq!(all.len(), fx.pinned.len() + fx.generated_per_tokenizer + 2 * fx.around_each.len());
        assert!(fx.pins[name]["tokenizer_sha256"].is_string());
        for tok in ["<|im_start|>", "<|im_end|>"] {
            assert!(
                first.iter().any(|s| s.contains(tok)),
                "{name}: generated strings must contain added token {tok:?}"
            );
        }
        let fallback = generated_strings(name, &added_contents(&serde_json::json!({})), &fx);
        assert_eq!(fallback.len(), fx.generated_per_tokenizer);
        assert!(
            fx.fallback_added
                .iter()
                .any(|tok| fallback.iter().any(|s| s.contains(tok.as_str()))),
            "{name}: fallback added tokens must be exercised"
        );
    }
}

// The admitted assets have these flags off. Exercise the active branches
// too, with overlapping special/non-special entries and a stock mini-vocab.
#[cfg(feature = "lean")]
#[test]
fn active_added_token_flags() {
    let fixture: Value = serde_json::from_str(CORPUS_JSON).unwrap();
    let probe = &fixture["flag_probe"];
    let bytes = serde_json::to_vec(&probe["spec"]).unwrap();
    let lean = neon_decode::lean::Tokenizer::load(&bytes).unwrap();
    #[cfg(feature = "hf")]
    let hf = tokenizers::Tokenizer::from_bytes(&bytes).unwrap();
    for row in probe["cases"].as_array().unwrap() {
        let s = row["text"].as_str().unwrap();
        let ids = lean.encode(s).unwrap();
        assert_eq!(serde_json::json!(ids), row["ids"], "{s:?}");
        #[cfg(feature = "hf")]
        assert_eq!(hf.encode(s, false).unwrap().get_ids(), ids.as_slice(), "{s:?}");
    }
}

/// The Gate 1 oracle comparison. Ignored by plain `cargo test`; the
/// fleet runner invokes it explicitly:
///
/// NEON_QWEN3_TOKENIZER=... NEON_QWEN35_TOKENIZER=... \
/// NEON_GEMMA4_TOKENIZER=... cargo test --features lean,hf \
///   --test corpus_gate lean_vs_hf_corpus_gate -- --ignored --exact --nocapture
#[cfg(all(feature = "lean", feature = "hf"))]
#[test]
#[ignore = "requires NEON_QWEN3_TOKENIZER, NEON_QWEN35_TOKENIZER, NEON_GEMMA4_TOKENIZER (pinned tokenizer.json files)"]
fn lean_vs_hf_corpus_gate() {
    let fx = load_fixture();
    let mut grand_strings = 0usize;
    let mut grand_tokens = 0usize;
    for name in NAMES {
        let env_key = format!("NEON_{}_TOKENIZER", name.to_uppercase());
        let path = std::env::var(&env_key)
            .unwrap_or_else(|_| panic!("set {env_key} to the pinned {name} tokenizer.json"));
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("read {name} tokenizer at {path}: {e}"));
        let pin = &fx.pins[name];
        let actual = neon_decode::sha256(&bytes);
        assert_eq!(pin["tokenizer_sha256"], actual, "{name} tokenizer sha256 mismatch for {path}");
        let dict: Value =
            serde_json::from_slice(&bytes).expect("tokenizer.json must be valid JSON");
        let all = all_strings(name, &dict, &fx);
        assert_eq!(
            all.len(),
            fx.pinned.len() + fx.generated_per_tokenizer + added_contents(&dict).len() * fx.around_each.len(),
            "{name}: string count"
        );
        let input_digest = strings_sha256(&all);
        assert_eq!(pin["strings_sha256"], input_digest, "{name} generator drift from Python");
        drop(dict);
        let lean = neon_decode::lean::Tokenizer::load(&bytes).expect("lean tokenizer load");
        let hf = tokenizers::Tokenizer::from_bytes(&bytes).expect("hf tokenizer load");
        let mut verified = Vec::new();
        for (index, s) in all.iter().enumerate() {
            let hf_ids = hf
                .encode(s.as_str(), false)
                .unwrap_or_else(|e| {
                    panic!("hf encode failed {name} index {index} string {s:?}: {e}")
                })
                .get_ids()
                .to_vec();
            let lean_ids = lean.encode(s).unwrap_or_else(|e| {
                panic!(
                    "lean encode failed {name} index {index} string {s:?}: {e}; hf_ids={hf_ids:?}"
                )
            });
            assert_eq!(
                lean_ids, hf_ids,
                "lean vs hf mismatch {name} index {index} string {s:?}\nlean={lean_ids:?}\nhf={hf_ids:?}"
            );
            verified.extend(lean_ids);
        }
        let total_tokens = verified.len();
        assert_eq!(pin["total_tokens"], total_tokens);
        assert_eq!(pin["ids_sha256_le"], neon_decode::ids_sha256(&verified), "{name}: stock ID drift");
        println!(
            "{name}: pinned={} generated={} matrix={} total_strings={} total_tokens={total_tokens} strings_sha256={} tokenizer_sha256={actual}",
            fx.pinned.len(),
            fx.generated_per_tokenizer,
            all.len() - fx.pinned.len() - fx.generated_per_tokenizer,
            all.len(),
            input_digest
        );
        grand_strings += all.len();
        grand_tokens += total_tokens;
    }
    println!("lean_vs_hf_corpus_gate: total_strings={grand_strings} total_tokens={grand_tokens}");
}
