//! The time of one search by each path of the vector leg through the Store, where every list and
//! every vector the walk reads is a row decoded, on one space grown from 1,000 random vectors of 64
//! numbers: what sets `GRAPH_FROM` (the notes, cw5-1). A measurement: it prints and asserts nothing
//! about time.

use super::*;
use super::graph_selected::Written;
use crate::index::vector::{score_by_graph, score_by_scan};
use std::time::{Duration, Instant};

/// Numbers in [-1, 1) by a fixed rule (xorshift), written as the text the embedder reads.
fn numbers(state: &mut u64, count: usize) -> Vec<f32> {
    (0..count)
        .map(|_| {
            *state ^= *state << 13;
            *state ^= *state >> 7;
            *state ^= *state << 17;
            (*state >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        })
        .collect()
}

#[test]
#[ignore = "thousands of fills through the store: run with --release --ignored --nocapture"]
fn the_time_of_one_search_by_the_graph_and_by_the_scan_through_the_store() {
    let (store, mut w) = Store::open_in_memory();
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut have = 0;
    for size in [1_000usize, 2_000, 4_000, 8_000] {
        let started = Instant::now();
        for i in have..size {
            let text = numbers(&mut state, 64).iter().map(f32::to_string).collect::<Vec<_>>().join(" ");
            let batch = entries_for(&store.snapshot(), &doc(&key(&NOTE, &format!("r{i:06}")), room("a"), 100, 0, &text, &[]), &Indexed { words: false, vector: true, graph: false });
            apply(&mut w, batch).expect("the row's index lands");
        }
        drain_vectors(&store, &mut w, &Written);
        have = size;
        let built = started.elapsed();
        let view = store.snapshot();
        let (mut by_graph, mut by_scan, mut found) = (Duration::ZERO, Duration::ZERO, 0usize);
        const QUERIES: usize = 20;
        for _ in 0..QUERIES {
            let query = numbers(&mut state, 64);
            let (mut graph, mut scan) = (BTreeMap::new(), BTreeMap::new());
            let started = Instant::now();
            score_by_graph(&view, Narrowing::Scope(&sees_all()), &BTreeSet::new(), &query, unnamed_space(), &mut graph);
            by_graph += started.elapsed();
            let started = Instant::now();
            score_by_scan(&view, Narrowing::Scope(&sees_all()), &BTreeSet::new(), &query, unnamed_space(), &mut scan);
            by_scan += started.elapsed();
            let top = |m: &BTreeMap<RowKey, f64>| {
                let mut all: Vec<(&RowKey, &f64)> = m.iter().collect();
                all.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
                all.into_iter().take(10).map(|(k, _)| k.clone()).collect::<Vec<_>>()
            };
            let exact = top(&scan);
            found += top(&graph).iter().filter(|k| exact.contains(k)).count();
        }
        eprintln!(
            "through the store, {size} vectors: recall at 10 {:.3}; one search by the graph {:?}, by the scan {:?}; grown in {built:.1?}",
            found as f64 / (QUERIES * 10) as f64,
            by_graph / QUERIES as u32,
            by_scan / QUERIES as u32
        );
    }
}
