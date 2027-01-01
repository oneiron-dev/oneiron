// SPDX-License-Identifier: Apache-2.0
//! The mode `csm8_cursor_mix_v2_text` on the byte fixture codec and small hand-made tables, over the in-memory
//! index model: B1, M2 and N2 on the params; N1 (the cut comes first) with the 50,000-turn footer; B4 across
//! scopes; B5 (0xFF in the window, continuation inside the turn); M1 (the rank of mapped hits); and the mix of
//! 4.5 against hand-computed FP64 values and a straightforward second implementation.
#[path = "support/bindings.rs"]
mod bindings;
#[path = "support/memory_text.rs"]
mod memory_text;
#[path = "support/splitmix.rs"]
mod random;
#[path = "support/index_files.rs"]
mod index_files;
#[path = "support/exact_memory_rule_fixtures.rs"]
mod fixtures;

use random::splitmix;

use memory_text::MemoryText;
use neon_decode::exact_memory::*;
use serde_json::{json, Value};
use std::sync::Arc;

/// The byte fixture codec's encoder: one id per byte.
struct ByteEncoder;

impl TextEncoder for ByteEncoder {
    fn encode_text(&self, text: &str) -> Result<Vec<u32>, String> { Ok(text.bytes().map(u32::from).collect()) }
}

fn params(update: Value) -> Params { Params::from_json(Some(&update)).unwrap() }

fn refused(update: Value) -> ModeError { Params::from_json(Some(&update)).unwrap_err() }

fn engine(p: Params, text: MemoryText, scopes: &[u64]) -> Engine {
    Engine::new(p, Arc::new(Vocab::bytes_codec()), scopes.to_vec(), Box::new(text)).unwrap()
}

fn bits(x: &[f32]) -> Vec<u32> { x.iter().map(|v| v.to_bits()).collect() }

#[test]
fn bindings_require_explicit_mode_and_keep_grants_separate_from_params() {
    use neon_decode::exact_memory_wire::parse_binding;
    bindings::check_refusals(|request| parse_binding(&request).unwrap_err().body);
    let mut grant = bindings::binding("v", &[10,20], json!({}));
    grant["exact_memory"].as_object_mut().unwrap().remove("params");
    let defaults = parse_binding(&grant).unwrap();
    assert_eq!(defaults.vault, "v");
    assert_eq!(defaults.scopes, [10,20]);
    assert_eq!(defaults.generation, None);
    assert_eq!(defaults.params, Params::default());
    grant["generation"] = json!(7);
    grant["exact_memory"]["params"] = json!({"min_len_bytes":24,"entropy_gate":false});
    let pinned = parse_binding(&grant).unwrap();
    assert_eq!(pinned.generation, Some(7));
    assert_eq!(pinned.params.min_len_bytes, 24);
    assert!(!pinned.params.entropy_gate);
    grant["generation"] = Value::Null;
    assert_eq!(parse_binding(&grant).unwrap().generation, None);
}

#[test]
fn b1_keys_outside_the_twelve_are_refused_by_name() {
    for key in ["scope_ids", "scopes", "agreement", "agreement_floor", "min_len", "Min_len_bytes", "x"] {
        let e = refused(json!({ "min_len_bytes": 16, key: 1 }));
        assert_eq!(e.code(), UNKNOWN_PARAM, "{e}");
        assert_eq!(e.key(), Some(key));
        assert!(e.detail().contains(key), "{e}");
        assert!(String::from(e).starts_with("unknown_param: "));
    }
    // An unknown key is refused even when a known key beside it is wrong.
    let e = refused(json!({ "min_len_bytes": 2, "agreement": 0.5 }));
    assert_eq!((e.code(), e.key()), (UNKNOWN_PARAM, Some("agreement")));
}

#[test]
fn b1_type_and_range_refusals_name_the_key() {
    let invalid = |update: Value, key: &str| {
        let e = Params::from_json(Some(&update)).unwrap_err();
        assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some(key)), "{update}: {e}");
        assert!(e.detail().contains(key), "{e}");
    };
    for (key, values) in json!({
        "suffix_window_bytes": [15, 128.0], "min_len_bytes": [3, 16.0, true, "16", -16],
        "len_ramp_bytes": [0.5, "12", false], "lookahead_bytes": [7], "max_tied_hits": [0, 300],
        "max_hits_examined": [0, 8], "policy": ["newest", 1], "recency_gamma": [0, 1.0000001],
        "lam_max": [0.995, -0.1], "entropy_gate": [1, "true"], "base": [1.5], "uncert_scale": [-0.01],
    }).as_object().unwrap() {
        for value in values.as_array().unwrap() {
            invalid(json!({(key): value}), key);
        }
    }
    invalid(json!({"min_len_bytes": 64, "suffix_window_bytes": 32}), "min_len_bytes");
    invalid(json!({"max_tied_hits": 300, "max_hits_examined": 299}), "max_hits_examined");
    for bad in [json!([1]), json!("x"), json!(3)] {
        let e = refused(bad);
        assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some("params")));
    }
    // An update that breaks a relation names the key it holds.
    let p = params(json!({"min_len_bytes": 32}));
    let e = p.updated(Some(&json!({"suffix_window_bytes": 16}))).unwrap_err();
    assert_eq!(e.key(), Some("suffix_window_bytes"), "{e}");
    let e = params(json!({})).updated(Some(&json!({"max_tied_hits": 257}))).unwrap_err();
    assert_eq!(e.key(), Some("max_tied_hits"), "{e}");
}

#[test]
fn m2_cost_knobs_have_no_page_top() {
    // Above the page's tops a value is taken (M2's case: max_hits_examined 4096 on the Owner's Setting).
    let p = params(json!({"max_hits_examined": 4096}));
    assert_eq!(p.max_hits_examined, 4096);
    let p = params(json!({
        "suffix_window_bytes": 4096, "min_len_bytes": 300, "len_ramp_bytes": 1000.0, "lookahead_bytes": 100000,
        "max_tied_hits": 65, "max_hits_examined": u64::from(u32::MAX),
    }));
    assert_eq!((p.suffix_window_bytes, p.min_len_bytes, p.lookahead_bytes, p.max_tied_hits),
               (4096, 300, 100000, 65));
    assert_eq!(p.len_ramp_bytes, 1000.0);
    assert_eq!(params(json!({"suffix_window_bytes": MAX_SUFFIX_WINDOW_BYTES})).suffix_window_bytes,
               MAX_SUFFIX_WINDOW_BYTES);
    // The runtime's own tops: the refusal names the largest value taken.
    let e = refused(json!({"suffix_window_bytes": MAX_SUFFIX_WINDOW_BYTES + 1}));
    assert_eq!(e.key(), Some("suffix_window_bytes"));
    assert!(e.detail().contains(&MAX_SUFFIX_WINDOW_BYTES.to_string()), "{e}");
    for key in ["lookahead_bytes", "max_tied_hits", "max_hits_examined"] {
        let e = refused(json!({ key: u64::from(u32::MAX) + 1 }));
        assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some(key)));
        assert!(e.detail().contains(&u32::MAX.to_string()), "{e}");
    }
    // The lower ends and the relation stay.
    assert_eq!(refused(json!({"max_tied_hits": 0})).key(), Some("max_tied_hits"));
    assert_eq!(refused(json!({"max_tied_hits": 20, "max_hits_examined": 19})).key(), Some("max_hits_examined"));
    assert_eq!(params(json!({"max_tied_hits": 20, "max_hits_examined": 20})).max_hits_examined, 20);
}

#[test]
fn echo_holds_the_twelve_keys_in_order_and_typed() {
    let p = params(json!({"len_ramp_bytes": 3, "recency_gamma": 1, "policy": "uniform", "entropy_gate": false,
                          "max_hits_examined": 4096}));
    let echo = p.to_json();
    let object = echo.as_object().unwrap();
    assert_eq!(object.keys().map(String::as_str).collect::<Vec<_>>(), PARAM_KEYS);
    for key in ["suffix_window_bytes", "min_len_bytes", "lookahead_bytes", "max_tied_hits", "max_hits_examined"] {
        assert!(object[key].is_u64(), "{key}");
    }
    for key in ["len_ramp_bytes", "recency_gamma", "lam_max", "base", "uncert_scale"] {
        assert!(object[key].is_f64(), "{key}");
    }
    assert_eq!(echo["len_ramp_bytes"].to_string(), "3.0");
    assert_eq!(echo["recency_gamma"].to_string(), "1.0");
    assert_eq!(echo["policy"], "uniform");
    assert_eq!(echo["entropy_gate"], false);
    assert_eq!(echo["max_hits_examined"], 4096);
    assert_eq!(Params::from_json(None).unwrap(), Params::default());
    assert_eq!(Params::from_json(Some(&Value::Null)).unwrap(), Params::default());
    assert_eq!(Params::from_json(Some(&echo)).unwrap(), p);
}

#[test]
fn n2_min_len_below_the_stride_is_refused_at_open_and_at_update() {
    let mut text = MemoryText::new();
    text.set_stride(5, 12);
    text.set_stride(6, 15);
    let vocab = Arc::new(Vocab::bytes_codec());
    let e = Engine::new(params(json!({"min_len_bytes": 8})), vocab.clone(), vec![5], Box::new(text.clone()))
        .err().unwrap();
    assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some("min_len_bytes")));
    assert!(e.detail().contains("12"), "{e}");
    // A scope that is not granted does not count.
    let mut engine = Engine::new(params(json!({"min_len_bytes": 12})), vocab.clone(), vec![5], Box::new(text.clone()))
        .unwrap();
    let e = engine.set_params(&json!({"min_len_bytes": 8, "lam_max": 0.5})).unwrap_err();
    assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some("min_len_bytes")));
    assert!(e.detail().contains("stride 12"), "{e}");
    assert_eq!(engine.params().min_len_bytes, 12);
    assert_eq!(engine.params().lam_max, 0.85);
    engine.set_params(&json!({"lam_max": 0.5})).unwrap();
    assert_eq!((engine.params().min_len_bytes, engine.params().lam_max), (12, 0.5));
    let e = Engine::new(params(json!({"min_len_bytes": 12})), vocab, vec![5, 6], Box::new(text)).err().unwrap();
    assert!(e.detail().contains("stride 15"), "{e}");
}

const FOOTER: &[u8; 16] = b"\"status\": \"ok\"}\n";

#[test]
fn n1_the_bound_comes_first_on_a_50000_turn_footer() {
    let mut text = MemoryText::new();
    // One old turn continues after the footer; 50,000 newer turns end with it.
    text.push(1, 0, [&b"{\"id\": 0, "[..], FOOTER, b"X more"].concat());
    for i in 1..=50_000u64 {
        text.push(1, i, [format!("{{\"id\": {i}, ").as_bytes(), FOOTER].concat());
    }
    let log = text.record();
    let mut e = engine(Params::default(), text.clone(), &[1]);
    e.commit_all(&b"{\"id\": 77777, \"status\": \"ok\"}\n".map(u32::from)).unwrap();
    let mut logits: Vec<f32> = (0..256).map(|i| (i as f32 * 0.37).sin()).collect();
    let before = bits(&logits);
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!(step.outcome, Outcome::NoContinuingHit);
    assert_eq!((step.hits_examined, step.hits_continuing, step.lam), (256, 0, 0.0));
    assert_eq!(bits(&logits), before, "untouched, bit for bit");
    {
        let log = log.lock().unwrap();
        assert_eq!(log.anchors, [(FOOTER.to_vec(), 256, 256)]);
        assert_eq!(log.reads, 0, "no byte of a dropped hit is read");
    }
    // The bound is the knob: asked for all of them (M2 takes it), the old turn is examined and mixes.
    let mut e = engine(params(json!({"max_hits_examined": 60000})), text, &[1]);
    e.commit_all(&b"{\"id\": 77777, \"status\": \"ok\"}\n".map(u32::from)).unwrap();
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!(step.outcome, Outcome::Mixed);
    assert_eq!((step.hits_examined, step.hits_continuing, step.top_token), (50_001, 1, Some(u32::from(b'X'))));
}

#[test]
fn n1_cut_first_is_not_filter_first() {
    const F: &[u8] = b"key=0123456789ab";
    let text = MemoryText::with_turns([
        (1, 1, [&b"zz"[..], F, b"OLD"].concat()),
        (1, 2, [&b"yy"[..], F, b"MID"].concat()),
        (1, 3, [&b"xx"[..], F].concat()),
        (1, 4, [&b"xx"[..], F].concat()),
        (1, 5, [&b"xx"[..], F].concat()),
    ]);
    let p = params(json!({"max_hits_examined": 4, "max_tied_hits": 4}));
    let mut e = engine(p.clone(), text.clone(), &[1]);
    e.commit_all(&[&b"ww"[..], F].concat().iter().map(|&b| u32::from(b)).collect::<Vec<_>>()).unwrap();
    let mut logits = vec![0.0f32; 256];
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!((step.hits_examined, step.hits_continuing, step.hits_mapped), (4, 1, 1));
    let turn_ids: Vec<u64> = e.last_lookup().examined().iter().map(|h| h.turn_id).collect();
    assert_eq!(turn_ids, [5, 4, 3, 2]);
    assert_eq!(e.last_distribution(), &[(u32::from(b'M'), 1.0)]);
    // The reference's order (keep the hits with a byte after them, then cut) also takes turn 1.
    let filter_first: Vec<u64> = text.all_hits(&[1], F).iter().filter(|h| h.off + 16 < h.turn_len)
        .take(4).map(|h| h.turn_id).collect();
    assert_eq!(filter_first, [2, 1]);
    let mut theirs = Vec::new();
    csm_distribution(&[u32::from(b'M'), u32::from(b'O')], Policy::NewestWins, 0.35, &mut theirs);
    assert_ne!(e.last_distribution(), theirs.as_slice());
}

#[test]
fn b4_turn_id_first_then_scope_then_offset() {
    let text = MemoryText::with_turns([
        (10, 7, b"the code is ALPHA; the code is ALEPH".to_vec()),
        (20, 7, b"the code is BETA".to_vec()),
        (20, 3, b"the code is DELTA".to_vec()),
        (10, 9, b"later: the code is GAMMA".to_vec()),
    ]);
    let p = params(json!({"min_len_bytes": 12, "suffix_window_bytes": 16}));
    let mut e = engine(p.clone(), text.clone(), &[10, 20]);
    e.commit_all(&b"so the code is ".map(u32::from)).unwrap();
    // "the code is " is 12 bytes; the window adds the space before it.
    let mut logits = vec![0.0f32; 256];
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    let order: Vec<(u64, u64, u32)> = e.last_lookup().examined().iter().map(|h| (h.turn_id, h.scope, h.off)).collect();
    assert_eq!(order, [(9, 10, 7), (7, 20, 0), (7, 10, 19), (7, 10, 0), (3, 20, 0)]);
    let lens: Vec<u32> = e.last_lookup().continuing().iter().map(|h| h.matched_len).collect();
    assert_eq!(lens, [13, 12, 13, 12, 12]);
    assert_eq!(step.l_max, 13);
    assert_eq!(e.last_mapped(), &[u32::from(b'G'), u32::from(b'A')]);
    // Scope 20 against scope 10 at the same turn id: scope 20 first.
    let mut e = engine(p, text, &[10, 20]);
    e.commit_all(&b"the code is ".map(u32::from)).unwrap();
    e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!(e.last_mapped(), &[u32::from(b'G'), u32::from(b'B'), u32::from(b'A'), u32::from(b'A'),
                                  u32::from(b'D')]);
}

#[test]
fn b5_a_window_behind_0xff_and_a_continuation_inside_its_turn() {
    let stored = b"the quick brown fox jumps over the lazy dog";
    let mut text = MemoryText::with_turns([(1, 1, stored.to_vec()), (1, 2, b"NEXT TURN BYTES".to_vec())]);
    let log = text.record();
    let mut e = engine(Params::default(), text, &[1]);
    // The cursor holds the stored text up to "over", then the byte token 0xFF, then 10 more bytes.
    e.commit_all(&b"the quick brown fox jumps over".map(u32::from)).unwrap();
    e.commit(0xFF).unwrap();
    e.commit_all(&b" the lazy ".map(u32::from)).unwrap();
    assert_eq!(e.window(), b" the lazy ");
    let mut logits = vec![0.5f32; 256];
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!((step.outcome, step.window_len), (Outcome::WindowShort, 10));
    assert!(logits.iter().all(|&x| x == 0.5));
    assert!(log.lock().unwrap().anchors.is_empty(), "no lookup for a short window");
    // Six more bytes: a 16-byte window; the bytes before 0xFF agree with the turn but are not matched.
    e.commit_all(&b"dog an".map(u32::from)).unwrap();
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!(step.outcome, Outcome::NoContinuingHit, "\" the lazy dog an\" is not stored");
    let mut e2 = engine(Params::default(), MemoryText::with_turns([(1, 1, stored.to_vec()),
        (1, 2, b"NEXT TURN BYTES".to_vec())]), &[1]);
    e2.commit_all(&b"the quick brown fox jumps over".map(u32::from)).unwrap();
    e2.commit(0xFF).unwrap();
    e2.commit_all(&b"jumps over the l".map(u32::from)).unwrap();
    let step = e2.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!(step.outcome, Outcome::Mixed);
    assert_eq!(step.l_max, 16, "never behind the 0xFF");
    assert_eq!(e2.last_lookup().tail(0), b"azy dog", "the continuation ends with its turn");
    assert_eq!(step.top_token, Some(u32::from(b'a')));
}

#[test]
fn m1_the_rank_counts_the_hits_that_map() {
    // A table without a token for 'Q': a tail that starts with it maps to no token.
    let entries: Vec<Option<Vec<u8>>> = (0..=255u8).map(|b| Some(if b == b'Q' { Vec::new() } else { vec![b] }))
        .collect();
    let vocab = Arc::new(Vocab::from_entries(entries, &[], "no-Q").unwrap());
    let text = MemoryText::with_turns([
        (1, 1, b"the tied anchor:B".to_vec()),
        (1, 2, b"the tied anchor:Q".to_vec()),
        (1, 3, b"the tied anchor:A".to_vec()),
    ]);
    let mut e = Engine::new(Params::default(), vocab, vec![1], Box::new(text)).unwrap();
    e.commit_all(&b"the tied anchor:".map(u32::from)).unwrap();
    let mut logits = vec![0.0f32; 256];
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!((step.hits_tied, step.hits_mapped), (3, 2));
    assert_eq!(e.last_mapped(), &[u32::from(b'A'), u32::from(b'B')]);
    let total = 1.0 + 0.35;
    assert_eq!(e.last_distribution(), &[(u32::from(b'A'), 1.0 / total), (u32::from(b'B'), 0.35 / total)]);
    let gamma_squared = 0.35f64 * 0.35;
    assert_ne!(e.last_distribution()[1].1, gamma_squared / (1.0 + gamma_squared));
}

#[test]
fn trie_matches_a_scan_and_keeps_the_smallest_id() {
    use std::cmp::Reverse;
    let mut entries: Vec<_> = ["a", "ab", "abc", "b", "ab", "", "abd", "日", "日本", "z", "abcde"]
        .map(|s| Some(s.as_bytes().to_vec())).into_iter().chain([None, Some(vec![0xE6])]).collect();
    let v = Vocab::from_entries(entries.clone(), &[9], "test").unwrap();
    assert_eq!(v.kind(9), EntryKind::Emptied);
    assert_eq!(v.kind(11), EntryKind::Inexact);
    assert_eq!(v.kind(5), EntryKind::Exact);
    assert!(v.token_bytes(9).is_empty());
    entries[9] = None;
    for text in [b"abcdef".as_slice(), b"abx", b"abdz", b"zz", b"q", "日本語".as_bytes(), &[0xE6, 0x97]] {
        for n in 0..=text.len() {
            let tail = &text[..n];
            let best = entries.iter().enumerate().filter_map(|(id, token)| {
                let bytes = token.as_ref()?;
                (!bytes.is_empty() && tail.starts_with(bytes)).then_some((bytes.len(), Reverse(id as u32)))
            }).max();
            assert_eq!(v.longest_prefix_token(tail), best.map(|(_, Reverse(id))| id), "{tail:?}");
            let exact = best.filter(|(len, _)| *len == n).map(|(_, Reverse(id))| id);
            assert_eq!(v.token_with_bytes(tail), exact, "{tail:?}");
        }
    }
}

#[test]
fn commit_entries_emptied_inexact_and_absent() {
    let entries = vec![Some(b"ab".to_vec()), Some(b"<x>".to_vec()), None, Some(b"cd".to_vec())];
    let vocab = Arc::new(Vocab::from_entries(entries, &[1], "test").unwrap());
    let mut e = Engine::new(Params::default(), vocab, vec![1], Box::new(MemoryText::new())).unwrap();
    e.commit_all(&[0, 1, 3]).unwrap();
    assert_eq!(e.cursor(), b"abcd");
    e.commit(2).unwrap();
    assert_eq!(e.cursor(), b"abcd\xff");
    assert!(e.commit(4).unwrap_err().contains("token 4"));
    let mut logits = vec![0.0f32; 3];
    assert!(e.mix(&ByteEncoder, &mut logits).unwrap_err().contains("3 logits for a vocabulary of 4"));
}

#[test]
fn the_cursor_is_bounded_and_keeps_the_last_bytes() {
    let mut e = engine(params(json!({"suffix_window_bytes": MAX_SUFFIX_WINDOW_BYTES})), MemoryText::new(), &[1]);
    let n = 3 * MAX_SUFFIX_WINDOW_BYTES as usize + 7;
    for i in 0..n {
        e.commit((i % 251) as u32).unwrap();
    }
    assert!(e.cursor().len() <= 2 * MAX_SUFFIX_WINDOW_BYTES as usize);
    assert_eq!(e.committed_bytes(), n as u64);
    let w = e.window();
    assert_eq!(w.len(), MAX_SUFFIX_WINDOW_BYTES as usize);
    assert!(w.iter().rev().enumerate().all(|(k, &b)| b as usize == (n - 1 - k) % 251));
}

#[test]
fn window_starts_behind_the_last_0xff() {
    let p = Params { suffix_window_bytes: 16, ..Params::default() };
    for a in 0..=40 {
        for b in a..=40 {
            let mut cursor: Vec<u8> = (0..40).collect();
            for at in [a, b].into_iter().filter(|at| *at < 40) { cursor[at] = 0xff; }
            for prefix in (0..=40).map(|n| &cursor[..n]) {
                let expected = prefix.iter().rev().take(16).take_while(|&&v| v != 0xff);
                assert!(window(prefix, &p).iter().rev().eq(expected), "{a} {b} {prefix:?}");
            }
        }
    }
}

/// A straightforward second implementation of 4.5, written from the page and the reference's order of
/// operations without the engine's passes: whole arrays, one operation at a time.
fn straightforward(logits: &[f32], mapped: &[u32], p: &Params, l_max: u32) -> (Vec<f32>, f64) {
    fn numpy_sum(a: &[f64]) -> f64 {
        if a.len() < 8 {
            return a.iter().fold(-0.0, |s, x| s + x);
        }
        if a.len() <= 128 {
            let mut r: Vec<f64> = a[..8].to_vec();
            let full = a.len() / 8 * 8;
            for block in a[8..full].chunks(8) {
                for j in 0..8 { r[j] += block[j]; }
            }
            let mut s = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
            for x in &a[full..] { s += x; }
            return s;
        }
        let half = a.len() / 2 / 8 * 8;
        numpy_sum(&a[..half]) + numpy_sum(&a[half..])
    }
    let mut tokens: Vec<u32> = Vec::new();
    let mut weights: Vec<f64> = Vec::new();
    for (rank, &v) in mapped.iter().enumerate() {
        let w = match p.policy {
            Policy::NewestWins => if rank == 0 { 1.0 } else { p.recency_gamma.powf(rank as f64) },
            Policy::Uniform => 1.0,
        };
        match tokens.iter().position(|&t| t == v) {
            Some(i) => weights[i] += w,
            None => { tokens.push(v); weights.push(w); }
        }
    }
    let mut total = weights[0];
    let mut c = 0.0;
    for &x in &weights[1..] {
        let t = total + x;
        c += if total.abs() >= x.abs() { (total - t) + x } else { (x - t) + total };
        total = t;
    }
    if c != 0.0 { total += c; }
    let m = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
    let e: Vec<f64> = logits.iter().map(|&x| (x as f64 - m).exp()).collect();
    let s = numpy_sum(&e);
    let pm: Vec<f64> = e.iter().map(|x| x / s).collect();
    let p_max = pm.iter().copied().fold(0.0, f64::max);
    let c_len = ((l_max - p.min_len_bytes + 1) as f64 / p.len_ramp_bytes).min(1.0);
    let u = if p.entropy_gate { (1.0 - p_max).clamp(0.0, 1.0) } else { 1.0 };
    let lam = (p.lam_max * c_len * (p.base + p.uncert_scale * u)).min(p.lam_max);
    let mut q: Vec<f64> = pm.iter().map(|x| (1.0 - lam) * x).collect();
    for (t, w) in tokens.iter().zip(&weights) {
        q[*t as usize] += lam * (w / total);
    }
    (q.iter().map(|&x| x.max(1e-30).ln() as f32).collect(), lam)
}

fn engine_mix(logits: &[f32], mapped: &[u32], p: &Params, l_max: u32) -> (Vec<f32>, MixResult) {
    let mut out = logits.to_vec();
    let mut csm = Vec::new();
    csm_distribution(mapped, p.policy, p.recency_gamma, &mut csm);
    let r = mix_logits(&mut out, &csm, l_max, p, &mut Vec::new()).unwrap();
    (out, r)
}

#[test]
fn mix_against_hand_computed_values() {
    // Four equal logits, one hit at L_max = min_len_bytes: c_len = 1/12, u = 0.75,
    // lam = 0.85 * (1/12) * (0.45 + 0.55 * 0.75) = 0.06109375.
    let p = Params::default();
    let (out, r) = engine_mix(&[0.0; 4], &[2], &p, 16);
    assert!((r.lam - 0.06109375).abs() < 1e-16, "{}", r.lam);
    assert_eq!((r.c_len, r.u, r.p_model_max), (1.0 / 12.0, 0.75, 0.25));
    let other: f64 = 0.25 * (1.0 - 0.06109375);
    let hit = other + 0.06109375;
    for (i, &x) in out.iter().enumerate() {
        let want = if i == 2 { hit } else { other };
        assert!((x as f64 - want.ln()).abs() < 1e-6, "{i}: {x} vs {}", want.ln());
    }
    // Entropy gate off: u = 1, lam = 0.85 / 12.
    let off = params(json!({"entropy_gate": false}));
    let (_, r) = engine_mix(&[0.0; 4], &[2], &off, 16);
    assert!((r.lam - 0.85 / 12.0).abs() < 1e-16);
    // c_len at 1 (L_max - min_len + 1 = 12 = len_ramp), a peaked model: p_max = 1 / (1 + 3 e^-10).
    let peaked = [10.0, 0.0, 0.0, 0.0];
    let (_, r) = engine_mix(&peaked, &[1], &p, 27);
    let p_max = 1.0 / (1.0 + 3.0 * (-10.0f64).exp());
    assert_eq!(r.c_len, 1.0);
    assert!((r.p_model_max - p_max).abs() < 1e-15);
    assert!((r.lam - 0.85 * (0.45 + 0.55 * (1.0 - p_max))).abs() < 1e-15);
    // lam capped by lam_max: base + uncert_scale * u above 1.
    let cap = params(json!({"lam_max": 0.5, "base": 1.0, "uncert_scale": 1.0}));
    let (out, r) = engine_mix(&[0.0; 4], &[0, 0, 3], &cap, 40);
    assert_eq!(r.lam, 0.5);
    // Uniform: three mapped hits, two on token 0: p_csm = (2/3, 1/3).
    let uni = params(json!({"policy": "uniform", "lam_max": 0.5, "base": 1.0, "uncert_scale": 1.0}));
    let (out_u, _) = engine_mix(&[0.0; 4], &[0, 3, 0], &uni, 40);
    assert!((out_u[0] as f64 - (0.125 + 0.5 * 2.0 / 3.0f64).ln()).abs() < 1e-6);
    assert!((out_u[3] as f64 - (0.125 + 0.5 / 3.0f64).ln()).abs() < 1e-6);
    // newest_wins on the same hits in another order: weights 1 + 0.35^1 on token 0 (ranks 0 and 1), 0.35^2.
    let w0 = 1.0 + 0.35;
    let w3 = 0.35f64.powi(2);
    assert!((out[0] as f64 - (0.125 + 0.5 * w0 / (w0 + w3)).ln()).abs() < 1e-6);
    assert!((out[3] as f64 - (0.125 + 0.5 * w3 / (w0 + w3)).ln()).abs() < 1e-6);
    assert!((out[1] as f64 - 0.125f64.ln()).abs() < 1e-6);
}

#[test]
fn mix_of_masked_logits_has_no_nan() {
    let p = Params::default();
    let logits = [1.0, f32::NEG_INFINITY, 0.5, f32::NEG_INFINITY];
    let (out, r) = engine_mix(&logits, &[3], &p, 30);
    assert!(out.iter().all(|x| x.is_finite()), "{out:?}");
    assert_eq!(out[1], LN_P_FLOOR, "a masked token not in p_csm comes out at ln(1e-30)");
    assert_eq!(out[3].to_bits(), (r.lam.ln() as f32).to_bits(), "a masked token the index maps to: ln(lam)");
    let (want, lam) = straightforward(&logits, &[3], &p, 30);
    assert_eq!((bits(&out), r.lam), (bits(&want), lam));
    let mut all_masked = [f32::NEG_INFINITY; 4];
    assert!(mix_logits(&mut all_masked, &[(0, 1.0)], 16, &p, &mut Vec::new()).unwrap_err().contains("finite"));
    for broken in [f32::NAN, f32::INFINITY] {
        let mut l = [0.0, broken, 1.0];
        assert!(mix_logits(&mut l, &[(0, 1.0)], 16, &p, &mut Vec::new()).unwrap_err().contains("NaN or +inf"));
    }
}

#[test]
fn mix_is_bit_equal_to_a_straightforward_implementation() {
    let mut state = 0x5EED_u64;
    let shapes: [(usize, f32); 6] = [(5, 4.0), (128, 8.0), (129, 3.0), (1000, 12.0), (4099, 20.0), (248_070, 9.0)];
    let settings = [
        json!({}),
        json!({"entropy_gate": false}),
        json!({"policy": "uniform"}),
        json!({"lam_max": 0.99, "base": 1.0, "uncert_scale": 1.0, "len_ramp_bytes": 1.0}),
        json!({"recency_gamma": 1.0, "min_len_bytes": 4, "len_ramp_bytes": 200.5}),
    ];
    for (case, &(n, spread)) in shapes.iter().enumerate() {
        let mut logits: Vec<f32> = (0..n).map(|_| {
            let r = (splitmix(&mut state) >> 40) as f32 / (1u64 << 24) as f32;
            (r - 0.5) * 2.0 * spread
        }).collect();
        if n > 8 {
            logits[3] = f32::NEG_INFINITY;
            logits[n / 2] = spread * 3.0;
        }
        for setting in &settings {
            let p = params(setting.clone());
            let mapped: Vec<u32> = (0..(case % 5 + 1) * 3).map(|_| (splitmix(&mut state) % n.min(7) as u64) as u32)
                .chain([3]).collect();
            for l_max in [p.min_len_bytes, p.min_len_bytes + 5, p.min_len_bytes + 300] {
                let (got, r) = engine_mix(&logits, &mapped, &p, l_max);
                let (want, lam) = straightforward(&logits, &mapped, &p, l_max);
                assert_eq!(r.lam.to_bits(), lam.to_bits(), "n {n} {setting} l_max {l_max}");
                assert!(bits(&got) == bits(&want), "n {n} {setting} l_max {l_max}");
            }
        }
    }
}

#[test]
fn mix_threads_give_the_same_bits() {
    let mut state = 0xABCD_u64;
    let n = 248_070;
    let logits: Vec<f32> = (0..n).map(|_| ((splitmix(&mut state) >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 30.0)
        .collect();
    let p = Params::default();
    let mut csm = Vec::new();
    csm_distribution(&[5, 9, 5, 70_000], p.policy, p.recency_gamma, &mut csm);
    let mut one = logits.clone();
    let r1 = mix_logits(&mut one, &csm, 21, &p, &mut Vec::new()).unwrap();
    for threads in [2, 3, 4, 7] {
        let mut many = logits.clone();
        let r = mix_logits_threaded(&mut many, &csm, 21, &p, &mut Vec::new(), threads).unwrap();
        assert_eq!(r.lam.to_bits(), r1.lam.to_bits());
        assert!(bits(&many) == bits(&one), "{threads} threads");
    }
    // Through the engine as well.
    let text = MemoryText::with_turns([(1, 1, b"0123456789abcdefXYZ".to_vec())]);
    let mut e = engine(Params::default(), text, &[1]);
    e.set_mix_threads(2);
    assert_eq!(e.mix_threads(), 2);
    e.commit_all(&b"0123456789abcdef".map(u32::from)).unwrap();
    let mut a = vec![0.25f32; 256];
    let step = e.mix(&ByteEncoder, &mut a).unwrap();
    let mut b = vec![0.25f32; 256];
    let mut csm = Vec::new();
    csm_distribution(&[u32::from(b'X')], Policy::NewestWins, 0.35, &mut csm);
    mix_logits(&mut b, &csm, step.l_max, &Params::default(), &mut Vec::new()).unwrap();
    assert_eq!(bits(&a), bits(&b));
}

include!("support/cases.rs");

cases!(
    exact_memory_fixtures, "exact_memory/exact_memory_fixtures.rs",
    a_every_file_has_the_manifest_bytes_and_digest,
    b_brute_force_matches_reproduce_both_orders,
    c_each_query_as_the_window_through_the_memory_model,
    c_uncut_expected_rows_agree_with_the_brute_force,
    d_the_stale_overwrite_picks_the_newer_value_at_rank_0,
    d_scopes_are_ordered_by_turn_id_first_then_scope,
);

cases!(
    exact_memory_reference, "exact_memory/exact_memory_reference.rs",
    mix_matches_the_reference_vectors,
    hex_floats_read_back,
);

cases!(
    exact_memory_real_index, "exact_memory/exact_memory_real_index.rs",
    every_scope_as_one_packed_lz4_part,
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    every_scope_as_one_packed_zstd_part,
    every_scope_as_one_dense_pair,
    every_scope_as_one_tail,
    every_scope_split_into_a_packed_part_a_dense_pair_and_a_tail,
);

cases!(
    exact_memory_index_differential, "exact_memory/exact_memory_index_differential.rs",
    lookup_and_mix_over_the_real_index_equal_the_model,
    indexed_tails_in_both_tail_modes_equal_the_model,
    #[ignore = "larger run (4 seeds of 120 vaults and 18 vaults of large tails): cargo test --release -- --ignored"]
    lookup_and_mix_over_the_real_index_equal_the_model_large,
    a_turn_that_ends_at_a_page_end_in_every_form,
    n2_is_checked_against_the_real_max_stride,
    a_granted_scope_with_nothing_attached_gives_no_hit,
    equal_turn_ids_in_two_scopes_order_by_scope,
);
