//! The recall of the vector graph against the scan, and the time of one search by each path, on
//! spaces of random vectors at the sizes and the beam the crate ships (`Sizes::DEFAULT`,
//! `BEAM_SEARCH`). A measurement, not a promise: it asserts only that the graph answers. The
//! numbers are in the crate's notes (cw4-5).

use crate::index::vector_graph::{BEAM_SEARCH, GraphChange, GraphRead, Node, Sizes, insert, search};
use leaf_analyzer::distance::PreparedCosine;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The graph in maps, filled as the store would fill it.
#[derive(Default)]
struct InMemory {
    lists: BTreeMap<Node, Vec<Node>>,
    vectors: BTreeMap<Node, Vec<f32>>,
    entry: Option<Node>,
}
impl GraphRead for InMemory {
    fn neighbours(&self, node: &[u8]) -> Option<Vec<Node>> {
        self.lists.get(node).cloned()
    }
    fn vector(&self, node: &[u8]) -> Option<Vec<f32>> {
        self.vectors.get(node).cloned()
    }
    fn entry(&self) -> Option<Node> {
        self.entry.clone()
    }
    fn first_node_but(&self, node: &[u8]) -> Option<Node> {
        self.lists.keys().find(|n| n.as_slice() != node).cloned()
    }
}
impl InMemory {
    fn apply(&mut self, change: GraphChange) {
        for (node, list) in change.lists {
            match list {
                Some(list) => self.lists.insert(node, list),
                None => self.lists.remove(&node),
            };
        }
        if let Some(entry) = change.entry {
            self.entry = entry;
        }
    }
}

/// Numbers in [-1, 1) by a fixed rule (xorshift), so every run measures the same space.
struct Numbers(u64);
impl Numbers {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
    fn vector(&mut self, dimensions: usize) -> Vec<f32> {
        (0..dimensions).map(|_| self.next()).collect()
    }
}

const DIMENSIONS: usize = 64;
const QUERIES: usize = 50;
const NEAREST: usize = 10;

/// Builds a space of `size` random vectors, then for each of [`QUERIES`] random queries compares the
/// graph's ten nearest with the scan's ten nearest. Gives (recall at ten, a graph search, a scan).
fn measure(size: usize) -> (f64, Duration, Duration) {
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
    let mut graph = InMemory::default();
    for i in 0..size {
        let node = (i as u32).to_be_bytes().to_vec();
        let vector = numbers.vector(DIMENSIONS);
        graph.vectors.insert(node.clone(), vector.clone());
        let change = insert(&graph, Sizes::DEFAULT, &node, &vector);
        graph.apply(change);
    }
    let (mut found, mut by_graph, mut by_scan) = (0usize, Duration::ZERO, Duration::ZERO);
    for _ in 0..QUERIES {
        let query = numbers.vector(DIMENSIONS);
        let started = Instant::now();
        let near: Vec<Node> = search(&graph, &query, BEAM_SEARCH, &mut |_| true).into_iter().take(NEAREST).map(|(n, _)| n).collect();
        by_graph += started.elapsed();
        let started = Instant::now();
        let prepared = PreparedCosine::new(&query);
        let mut all: Vec<(f32, &Node)> = graph.vectors.iter().map(|(n, v)| (prepared.distance(v), n)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        let exact: Vec<Node> = all.into_iter().take(NEAREST).map(|(_, n)| n.clone()).collect();
        by_scan += started.elapsed();
        found += near.iter().filter(|n| exact.contains(n)).count();
    }
    let recall = found as f64 / (QUERIES * NEAREST) as f64;
    (recall, by_graph / QUERIES as u32, by_scan / QUERIES as u32)
}

fn report(size: usize) {
    let (recall, graph, scan) = measure(size);
    eprintln!("space of {size} random vectors of {DIMENSIONS}: recall at {NEAREST} {recall:.3}; one search by the graph {graph:?}, by the scan {scan:?}");
    assert!(recall > 0.0, "the graph answers");
}

#[test]
#[ignore = "a measurement of minutes in a debug build: run with --release --ignored --nocapture"]
fn the_recall_and_the_time_of_the_graph_against_the_scan_on_5000_random_vectors() {
    report(5_000);
}

#[test]
#[ignore = "a measurement of minutes in a debug build: run with --release --ignored --nocapture"]
fn the_recall_and_the_time_of_the_graph_against_the_scan_on_20000_random_vectors() {
    report(20_000);
}
