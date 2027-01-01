// SPDX-License-Identifier: Apache-2.0
//! Independent ONIX0001 section 12 oracle. A row is [qs, len, count, scope, turn_id, off].
//! Both the real index and the plain scan must satisfy the same lookup contract.
use neon_decode::exact_memory::{lookup, Lookup, Params};
use neon_decode::index::{AnchorHit, ExactText};
use serde::Deserialize;
use std::{cmp::Reverse, collections::BTreeSet, fs, path::PathBuf};

pub const CASES: [&str; 4] = [
    "01_en_midword_and_code",
    "02_ja_unbroken_cjk_and_mixed",
    "03_stale_overwrite_en_ja",
    "04_multiscope_and_edge_cases",
];

type Row = [u64; 6];

#[derive(Deserialize)]
pub struct Turn {
    pub scope: u64,
    pub turn_id: u64,
    pub text_utf8: String,
    tokens_u32: Vec<u32>,
}

#[derive(Deserialize)]
pub struct Query {
    qid: String,
    query_utf8: String,
    query_tokens_u32: Vec<u32>,
    min_len: u32,
    scopes: Option<Vec<u64>>,
    pub limit: usize,
    expected_canonical: Vec<Row>,
    pub expected_newest: Vec<Row>,
}

#[derive(Deserialize)]
pub struct Case {
    pub name: String,
    encoding: String,
    pub turns: Vec<Turn>,
    #[serde(skip)]
    pub queries: Vec<Query>,
}

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/onix/rust-reference-fixtures")
}

pub fn load(name: &str) -> Case {
    let dir = root().join(name);
    let mut case: Case = serde_json::from_slice(&fs::read(dir.join("corpus.json")).unwrap()).unwrap();
    assert_eq!(case.name, name);
    assert_eq!(case.encoding, "utf8_bytes_plus_1");
    let tokens = |s: &str| s.bytes().map(|b| u32::from(b) + 1).collect::<Vec<_>>();
    for t in &case.turns {
        assert_eq!(t.tokens_u32, tokens(&t.text_utf8), "{name}");
    }
    for line in fs::read_to_string(dir.join("expected_answers.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        let q: Query = serde_json::from_str(line).unwrap();
        assert_eq!(q.query_tokens_u32, tokens(&q.query_utf8), "{name}/{}", q.qid);
        case.queries.push(q);
    }
    case
}

impl Case {
    pub fn all_scopes(&self) -> Vec<u64> {
        self.turns.iter().map(|t| t.scope).collect::<BTreeSet<_>>().into_iter().collect()
    }

    fn granted(&self, q: &Query) -> Vec<u64> {
        q.scopes.clone().unwrap_or_else(|| self.all_scopes())
    }

    // Keep corpus order so each stable sort starts from the same tie order.
    fn matches(&self, q: &Query) -> Vec<Row> {
        let scopes = self.granted(q);
        let visible: Vec<_> = self.turns.iter().filter(|t| scopes.contains(&t.scope)).collect();
        let query = q.query_utf8.as_bytes();
        let mut rows = Vec::new();
        for turn in &visible {
            let text = turn.text_utf8.as_bytes();
            for qs in 0..query.len() {
                for off in 0..text.len() {
                    if qs > 0 && off > 0 && query[qs - 1] == text[off - 1] {
                        continue; // extendible to the left
                    }
                    let len = query[qs..].iter().zip(&text[off..]).take_while(|(a, b)| a == b).count();
                    if len >= q.min_len as usize && len != 0 {
                        let cue = &query[qs..qs + len];
                        let count = visible
                            .iter()
                            .flat_map(|t| t.text_utf8.as_bytes().windows(len))
                            .filter(|w| *w == cue)
                            .count();
                        rows.push([
                            qs as u64,
                            len as u64,
                            count as u64,
                            turn.scope,
                            turn.turn_id,
                            off as u64,
                        ]);
                    }
                }
            }
        }
        rows
    }

    fn checked_rows(&self, q: &Query) -> Vec<Row> {
        let mut newest = self.matches(q);
        let mut canonical = newest.clone();
        canonical.sort_by_key(|r| (Reverse(r[1]), r[2], r[0], r[4], r[5]));
        newest.sort_by_key(|r| (Reverse((r[1], r[4], r[3], r[5])), r[2], r[0]));
        let n = if q.limit == 0 { newest.len() } else { q.limit.min(newest.len()) };
        assert_eq!(&canonical[..n], q.expected_canonical.as_slice(), "{}/{}: canonical", self.name, q.qid);
        assert_eq!(&newest[..n], q.expected_newest.as_slice(), "{}/{}: newest", self.name, q.qid);
        newest
    }

    fn check_query(&self, text: &mut dyn ExactText, q: &Query, rows: &[Row]) {
        let ctx = format!("{}/{}", self.name, q.qid);
        let query = q.query_utf8.as_bytes();
        let p = Params {
            min_len_bytes: q.min_len,
            suffix_window_bytes: (query.len() as u32).max(16),
            max_hits_examined: 1 << 20,
            max_tied_hits: 1 << 20,
            lookahead_bytes: 64,
            ..Params::default()
        };
        let mut out = Lookup::default();
        lookup(text, &self.granted(q), query, &p, &mut out).unwrap_or_else(|e| panic!("{ctx}: {e}"));

        // Every anchor occurrence lies in exactly one maximal row ending at the query's end.
        let mut expected = Vec::new();
        for &[qs, len, _, scope, id, off] in rows {
            if qs + len == query.len() as u64 {
                let turn = self.turns.iter().find(|t| (t.scope, t.turn_id) == (scope, id)).unwrap();
                let offset = off + len - u64::from(q.min_len);
                expected.push(((id, scope, offset), len, turn.text_utf8.as_bytes()));
            }
        }
        expected.sort_by_key(|&(key, ..)| Reverse(key));
        let key = |h: &AnchorHit| (h.turn_id, h.scope, u64::from(h.off));
        assert_eq!(out.examined().len(), expected.len(), "{ctx}: examined");
        for (h, &(id, _, turn)) in out.examined().iter().zip(&expected) {
            assert_eq!((key(h), h.turn_len as usize), (id, turn.len()), "{ctx}: examined");
        }
        expected.retain(|&((_, _, off), _, turn)| off + u64::from(q.min_len) < turn.len() as u64);
        assert_eq!(out.continuing().len(), expected.len(), "{ctx}: continuing");
        for (s, &(id, len, _)) in out.continuing().iter().zip(&expected) {
            assert_eq!((key(&s.hit), u64::from(s.matched_len)), (id, len), "{ctx}: continuing");
        }
        let longest = expected.iter().map(|e| e.1).max().unwrap_or(0);
        assert_eq!(u64::from(out.l_max()), longest, "{ctx}: L_max");
        expected.retain(|e| e.1 == longest);
        assert_eq!(out.tied().len(), expected.len(), "{ctx}: tied");
        for (i, (s, (id, len, turn))) in out.tied().iter().zip(expected).enumerate() {
            assert_eq!((key(&s.hit), u64::from(s.matched_len)), (id, len), "{ctx}: tie {i}");
            let from = id.2 as usize + q.min_len as usize;
            assert_eq!(out.tail(i), &turn[from..(from + 64).min(turn.len())], "{ctx}: continuation {i}");
        }
    }
}

pub fn check_all<T: ExactText>(make: impl Fn(&Case) -> T) -> usize {
    let mut checked = 0;
    let mut uncut = 0;
    for case in CASES.map(load) {
        let mut text = make(&case);
        for q in &case.queries {
            let rows = case.checked_rows(q);
            let expected = if q.expected_newest.len() < q.limit {
                uncut += 1;
                &q.expected_newest
            } else {
                &rows
            };
            case.check_query(&mut text, q, expected);
            checked += 1;
        }
    }
    assert_eq!(uncut, 15);
    checked
}
