// SPDX-License-Identifier: Apache-2.0
//! The Wonder company's four rule fixtures (`tests/fixtures/onix/rust-reference-fixtures/`) and the checks of
//! the exact-memory lookup against them, written over `&mut dyn ExactText` so that the same checks run through
//! the in-memory model and through the real index.
//!
//! A row is `(qs, len, count, scope, turn_id, off)` (`row_less_newest` of `csm_store.c`); a maximal exact match
//! is defined in section 12 of the ONIX0001 layout page. The corpus encodes a byte `b` as the token `b + 1`.
#![allow(dead_code)]
use neon_decode::exact_memory::{lookup, Lookup, Params};
use neon_decode::index::ExactText;
use serde_json::Value;
use std::path::PathBuf;

pub const CASES: [&str; 4] = [
    "01_en_midword_and_code",
    "02_ja_unbroken_cjk_and_mixed",
    "03_stale_overwrite_en_ja",
    "04_multiscope_and_edge_cases",
];

pub type Row = [u64; 6];

#[derive(Clone, Debug)]
pub struct Turn {
    pub scope: u64,
    pub turn_id: u64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Query {
    pub qid: String,
    pub bytes: Vec<u8>,
    pub min_len: u32,
    pub scopes: Option<Vec<u64>>,
    pub limit: usize,
    pub expected_canonical: Vec<Row>,
    pub expected_newest: Vec<Row>,
}

#[derive(Clone, Debug)]
pub struct Case {
    pub name: String,
    pub turns: Vec<Turn>,
    pub queries: Vec<Query>,
}

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/onix/rust-reference-fixtures")
}

fn tokens_of(v: &Value) -> Vec<u64> { v.as_array().unwrap().iter().map(|t| t.as_u64().unwrap()).collect() }

fn rows_of(v: &Value) -> Vec<Row> {
    v.as_array().unwrap().iter().map(|r| {
        let r = tokens_of(r);
        [r[0], r[1], r[2], r[3], r[4], r[5]]
    }).collect()
}

/// Read one case. The corpus's `tokens_u32` must be its UTF-8 bytes plus one: that pins our reading of the bytes.
pub fn load(name: &str) -> Case {
    let dir = root().join(name);
    let corpus: Value = serde_json::from_slice(&std::fs::read(dir.join("corpus.json")).unwrap()).unwrap();
    assert_eq!(corpus["encoding"], "utf8_bytes_plus_1");
    let turns: Vec<Turn> = corpus["turns"].as_array().unwrap().iter().map(|t| {
        let bytes = t["text_utf8"].as_str().unwrap().as_bytes().to_vec();
        let tokens = tokens_of(&t["tokens_u32"]);
        assert_eq!(tokens, bytes.iter().map(|&b| u64::from(b) + 1).collect::<Vec<_>>(), "{name}");
        Turn { scope: t["scope"].as_u64().unwrap(), turn_id: t["turn_id"].as_u64().unwrap(), bytes }
    }).collect();
    let text = std::fs::read_to_string(dir.join("expected_answers.jsonl")).unwrap();
    let queries = text.lines().filter(|l| !l.trim().is_empty()).map(|line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let bytes = q["query_utf8"].as_str().unwrap().as_bytes().to_vec();
        assert_eq!(tokens_of(&q["query_tokens_u32"]), bytes.iter().map(|&b| u64::from(b) + 1).collect::<Vec<_>>());
        Query {
            qid: q["qid"].as_str().unwrap().to_owned(),
            bytes,
            min_len: q["min_len"].as_u64().unwrap() as u32,
            scopes: q["scopes"].as_array().map(|a| a.iter().map(|s| s.as_u64().unwrap()).collect()),
            limit: q["limit"].as_u64().unwrap() as usize,
            expected_canonical: rows_of(&q["expected_canonical"]),
            expected_newest: rows_of(&q["expected_newest"]),
        }
    }).collect();
    Case { name: name.to_owned(), turns, queries }
}

impl Case {
    pub fn all_scopes(&self) -> Vec<u64> {
        let mut s: Vec<u64> = self.turns.iter().map(|t| t.scope).collect();
        s.sort_unstable();
        s.dedup();
        s
    }

    pub fn granted(&self, q: &Query) -> Vec<u64> { q.scopes.clone().unwrap_or_else(|| self.all_scopes()) }

    pub fn turn(&self, scope: u64, turn_id: u64) -> &Turn {
        self.turns.iter().find(|t| t.scope == scope && t.turn_id == turn_id).unwrap()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Canonical,
    Newest,
}

/// Every maximal exact match of `query` in the visible turns, by brute force (section 12), in `order`, cut at
/// `limit` (0 = all). Turns are taken in corpus order and the sort is stable.
pub fn mems(case: &Case, query: &[u8], min_len: u32, scopes: &[u64], limit: usize, order: Order) -> Vec<Row> {
    let m = query.len();
    let visible: Vec<&Turn> = case.turns.iter().filter(|t| scopes.contains(&t.scope)).collect();
    let mut rows: Vec<Row> = Vec::new();
    if m < min_len as usize {
        return rows;
    }
    let count = |sub: &[u8]| -> u64 {
        visible.iter().map(|t| t.bytes.windows(sub.len()).filter(|w| *w == sub).count() as u64).sum()
    };
    for t in &visible {
        let n = t.bytes.len();
        for qs in 0..m {
            for off in 0..n {
                if query[qs] != t.bytes[off] || (qs > 0 && off > 0 && query[qs - 1] == t.bytes[off - 1]) {
                    continue;
                }
                let mut len = 1;
                while qs + len < m && off + len < n && query[qs + len] == t.bytes[off + len] {
                    len += 1;
                }
                if len >= min_len as usize {
                    let c = count(&query[qs..qs + len]);
                    rows.push([qs as u64, len as u64, c, t.scope, t.turn_id, off as u64]);
                }
            }
        }
    }
    match order {
        // len desc, count asc, qs asc, turn_id asc, off asc
        Order::Canonical => rows.sort_by_key(|r| (std::cmp::Reverse(r[1]), r[2], r[0], r[4], r[5])),
        // B4 (`row_less_newest`): len desc, turn_id desc, scope desc, off desc, count asc, qs asc
        Order::Newest => rows.sort_by_key(|r| (std::cmp::Reverse(r[1]), std::cmp::Reverse(r[4]),
            std::cmp::Reverse(r[3]), std::cmp::Reverse(r[5]), r[2], r[0])),
    }
    if limit > 0 {
        rows.truncate(limit);
    }
    rows
}

/// What the rows of one query say the lookup must find with the query as the window and `min_len_bytes =
/// min_len`: every occurrence of the anchor (the window's last `min_len` bytes) lies in exactly one row that
/// ends at the query's end, `(scope, turn_id, off + len - min_len)` with L = len.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    /// `(turn_id, scope, anchor offset, L, turn ends after the anchor)` in the order of B4.
    pub examined: Vec<(u64, u64, u64, u64, bool)>,
    pub l_max: u64,
}

pub fn expected(case: &Case, q: &Query, rows: &[Row]) -> Expected {
    let m = q.bytes.len() as u64;
    let ml = u64::from(q.min_len);
    let mut examined: Vec<(u64, u64, u64, u64, bool)> = rows.iter().filter(|r| r[0] + r[1] == m).map(|r| {
        let turn_len = case.turn(r[3], r[4]).bytes.len() as u64;
        let anchor = r[5] + r[1] - ml;
        (r[4], r[3], anchor, r[1], anchor + ml >= turn_len)
    }).collect();
    examined.sort_by_key(|e| (std::cmp::Reverse(e.0), std::cmp::Reverse(e.1), std::cmp::Reverse(e.2)));
    let l_max = examined.iter().filter(|e| !e.4).map(|e| e.3).max().unwrap_or(0);
    Expected { examined, l_max }
}

/// The params of a fixture query: the query is the whole window; no bound binds.
pub fn query_params(q: &Query) -> Params {
    Params {
        min_len_bytes: q.min_len,
        suffix_window_bytes: (q.bytes.len() as u32).max(16),
        max_hits_examined: 1 << 20,
        max_tied_hits: 1 << 20,
        lookahead_bytes: 64,
        ..Params::default()
    }
}

/// Check the lookup of one query through `text` (which must hold the case's turns): the examined hits, their
/// turn-ending rule (N1), the matched lengths, L_max, the ties in the order of B4 and their continuation bytes.
/// `rows` are the query's maximal matches, uncut, in the newest order.
pub fn check_query(text: &mut dyn ExactText, case: &Case, q: &Query, rows: &[Row]) -> Lookup {
    let p = query_params(q);
    let scopes = case.granted(q);
    let want = expected(case, q, rows);
    let mut out = Lookup::default();
    lookup(text, &scopes, &q.bytes, &p, &mut out).unwrap_or_else(|e| panic!("{}/{}: {e}", case.name, q.qid));
    let ctx = format!("{}/{}", case.name, q.qid);
    let examined: Vec<(u64, u64, u64)> = out.examined().iter().map(|h| (h.turn_id, h.scope, u64::from(h.off))).collect();
    let want_examined: Vec<(u64, u64, u64)> = want.examined.iter().map(|e| (e.0, e.1, e.2)).collect();
    assert_eq!(examined, want_examined, "{ctx}: examined");
    for h in out.examined() {
        assert_eq!(h.turn_len as usize, case.turn(h.scope, h.turn_id).bytes.len(), "{ctx}: turn_len");
    }
    let continuing: Vec<(u64, u64, u64, u64)> = out.continuing().iter()
        .map(|s| (s.hit.turn_id, s.hit.scope, u64::from(s.hit.off), u64::from(s.matched_len))).collect();
    let want_continuing: Vec<(u64, u64, u64, u64)> = want.examined.iter().filter(|e| !e.4)
        .map(|e| (e.0, e.1, e.2, e.3)).collect();
    assert_eq!(continuing, want_continuing, "{ctx}: continuing hits and their L");
    assert_eq!(u64::from(out.l_max()), want.l_max, "{ctx}: L_max");
    let tied: Vec<(u64, u64, u64)> = out.tied().iter().map(|s| (s.hit.turn_id, s.hit.scope, u64::from(s.hit.off)))
        .collect();
    let want_tied: Vec<(u64, u64, u64)> = want_continuing.iter().filter(|e| e.3 == want.l_max)
        .map(|e| (e.0, e.1, e.2)).collect();
    assert_eq!(tied, want_tied, "{ctx}: ties at L_max in B4 order");
    for (i, s) in out.tied().iter().enumerate() {
        let turn = &case.turn(s.hit.scope, s.hit.turn_id).bytes;
        let from = s.hit.off as usize + q.min_len as usize;
        assert_eq!(out.tail(i), &turn[from..(from + 64).min(turn.len())], "{ctx}: continuation of tie {i}");
    }
    out
}

/// All checks of all four cases through the text that `make` builds for a case.
pub fn check_all(make: &mut dyn FnMut(&Case) -> Box<dyn ExactText>) -> usize {
    let mut checked = 0;
    for name in CASES {
        let case = load(name);
        let mut text = make(&case);
        for q in &case.queries {
            let rows = mems(&case, &q.bytes, q.min_len, &case.granted(q), 0, Order::Newest);
            check_query(text.as_mut(), &case, q, &rows);
            checked += 1;
        }
    }
    checked
}
