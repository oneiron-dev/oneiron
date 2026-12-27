// SPDX-License-Identifier: Apache-2.0
//! The four rule fixtures of the Wonder company against the exact-memory lookup: (a) every file has the bytes
//! and SHA-256 of MANIFEST.json; (b) a brute-force maximal-exact-match finder reproduces `expected_canonical`
//! and `expected_newest` of every query; (c) each query as the window gives the examined hits, matched
//! lengths, L_max and ties the rows say (with the turn-ending rule of N1); (d) the stale overwrite picks the
//! newer value at rank 0 and scopes are ordered as B4 says (turn id first).
#[path = "../support/exact_memory_rule_fixtures.rs"]
mod fixtures;
#[path = "../support/memory_text.rs"]
mod memory_text;

use fixtures::{Case, Order};
use memory_text::MemoryText;
use neon_decode::exact_memory::{Engine, Outcome, Params, TextEncoder, Vocab};
use neon_decode::index::ExactText;
use serde_json::Value;
use std::sync::Arc;

struct ByteEncoder;

impl TextEncoder for ByteEncoder {
    fn encode_text(&self, text: &str) -> Result<Vec<u32>, String> { Ok(text.bytes().map(u32::from).collect()) }
}

fn memory(case: &Case) -> MemoryText {
    MemoryText::with_turns(case.turns.iter().map(|t| (t.scope, t.turn_id, t.bytes.clone())))
}

pub(super) fn a_every_file_has_the_manifest_bytes_and_digest() {
    let manifest: Value = serde_json::from_slice(&std::fs::read(fixtures::root().join("MANIFEST.json")).unwrap())
        .unwrap();
    assert_eq!(manifest["format"], "CSM8STO1");
    let cases = manifest["cases"].as_array().unwrap();
    assert_eq!(cases.iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), fixtures::CASES);
    let mut files = 0;
    for c in cases {
        let case = fixtures::load(c["name"].as_str().unwrap());
        assert_eq!(case.turns.len() as u64, c["n_turns"].as_u64().unwrap());
        assert_eq!(case.queries.len() as u64, c["n_queries"].as_u64().unwrap());
        for key in ["csm_v1_files", "csm_v2_files"] {
            for f in c[key].as_array().unwrap() {
                let bytes = std::fs::read(fixtures::root().join(f["file"].as_str().unwrap())).unwrap();
                assert_eq!(bytes.len() as u64, f["bytes"].as_u64().unwrap(), "{}", f["file"]);
                assert_eq!(neon_decode::sha256(&bytes), f["sha256"].as_str().unwrap(), "{}", f["file"]);
                assert_eq!(&bytes[..8], b"CSM8STO1");
                files += 1;
            }
        }
    }
    assert_eq!(files, 10);
}

pub(super) fn b_brute_force_matches_reproduce_both_orders() {
    let mut queries = 0;
    for name in fixtures::CASES {
        let case = fixtures::load(name);
        for q in &case.queries {
            let scopes = case.granted(q);
            let canonical = fixtures::mems(&case, &q.bytes, q.min_len, &scopes, q.limit, Order::Canonical);
            let newest = fixtures::mems(&case, &q.bytes, q.min_len, &scopes, q.limit, Order::Newest);
            assert_eq!(canonical, q.expected_canonical, "{name}/{}: canonical", q.qid);
            assert_eq!(newest, q.expected_newest, "{name}/{}: newest", q.qid);
            queries += 1;
        }
    }
    assert_eq!(queries, 18);
}

pub(super) fn c_each_query_as_the_window_through_the_memory_model() {
    let checked = fixtures::check_all(&mut |case: &Case| Box::new(memory(case)) as Box<dyn ExactText>);
    assert_eq!(checked, 18);
}

pub(super) fn c_uncut_expected_rows_agree_with_the_brute_force() {
    // Where a query's expected rows were not cut by its limit, they are the whole answer: the lookup's check
    // against them needs no row of ours.
    let mut whole = 0;
    for name in fixtures::CASES {
        let case = fixtures::load(name);
        let mut text = memory(&case);
        for q in case.queries.iter().filter(|q| q.expected_newest.len() < q.limit) {
            fixtures::check_query(&mut text, &case, q, &q.expected_newest);
            whole += 1;
        }
    }
    assert_eq!(whole, 15);
}

fn run_query(case: &Case, text: MemoryText, query: &[u8], min_len: u32, scopes: &[u64]) -> Engine {
    let p = Params::from_json(Some(&serde_json::json!({"min_len_bytes": min_len}))).unwrap();
    let mut e = Engine::new(p, Arc::new(Vocab::bytes_codec()), scopes.to_vec(), Box::new(text)).unwrap();
    e.commit_all(&query.iter().map(|&b| u32::from(b)).collect::<Vec<_>>()).unwrap();
    let mut logits = vec![0.0f32; 256];
    let step = e.mix(&ByteEncoder, &mut logits).unwrap();
    assert_eq!(step.outcome, Outcome::Mixed, "{}", case.name);
    let top = logits.iter().enumerate().fold((0, f32::NEG_INFINITY), |a, (i, &x)| if x > a.1 { (i, x) } else { a });
    assert_eq!(Some(top.0 as u32), step.top_token, "the greedy pick on flat logits is the rank-0 token");
    e
}

pub(super) fn d_the_stale_overwrite_picks_the_newer_value_at_rank_0() {
    let case = fixtures::load("03_stale_overwrite_en_ja");
    let e = run_query(&case, memory(&case), b"The exact passkey for KVAL-7777 is ", 8, &[7]);
    let tied: Vec<u64> = e.last_lookup().tied().iter().map(|s| s.hit.turn_id).collect();
    assert_eq!(tied, [3, 1], "both values tie at L = 35; the turn learned last is first");
    assert_eq!(e.last_lookup().l_max(), 35);
    assert_eq!(e.last_mapped(), &[u32::from(b'8'), u32::from(b'1')]);
    let d = e.last_distribution();
    assert_eq!(d[0].0, u32::from(b'8'));
    assert!(d[0].1 > d[1].1);
    // Japanese: the newer "新しい値" (E6 96 B0 ...) against the older "古い値" (E5 8F A4 ...).
    let e = run_query(&case, memory(&case), "識別子J-42の合言葉は".as_bytes(), 6, &[7]);
    let tied: Vec<u64> = e.last_lookup().tied().iter().map(|s| s.hit.turn_id).collect();
    assert_eq!(tied, [5, 4]);
    assert_eq!(e.last_mapped(), &[0xE6, 0xE5]);
}

pub(super) fn d_scopes_are_ordered_by_turn_id_first_then_scope() {
    let case = fixtures::load("04_multiscope_and_edge_cases");
    let order = |e: &Engine| -> Vec<(u64, u64)> {
        e.last_lookup().tied().iter().map(|s| (s.hit.scope, s.hit.turn_id)).collect()
    };
    // As the fixture holds it: scope 20's turn 4 is newer than scope 10's turn 3.
    let e = run_query(&case, memory(&case), b"token=ALPHA", 4, &[10, 20]);
    assert_eq!(order(&e), [(20, 4), (10, 3)]);
    assert_eq!(e.last_mapped(), &[u32::from(b' '), u32::from(b' ')]);
    // The same text with scope 10's turn renumbered: equal turn ids put scope 20 first; a larger turn id in
    // scope 10 puts scope 10 first.
    for (id, want) in [(4, [(20, 4), (10, 4)]), (6, [(10, 6), (20, 4)])] {
        let mut text = MemoryText::new();
        for t in &case.turns {
            let turn_id = if t.scope == 10 && t.turn_id == 3 { id } else { t.turn_id };
            text.push(t.scope, turn_id, t.bytes.clone());
        }
        let e = run_query(&case, text, b"token=ALPHA", 4, &[10, 20]);
        assert_eq!(order(&e), want);
    }
    // A scope that is not granted is not read.
    let e = run_query(&case, memory(&case), b"token=ALPHA", 4, &[10]);
    assert_eq!(order(&e), [(10, 3)]);
}
