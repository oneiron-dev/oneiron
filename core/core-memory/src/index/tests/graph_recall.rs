//! The recall of the vector graph against the scan, and the time of one search by each path, on
//! spaces of random vectors at the sizes the crate ships (`Sizes::DEFAULT`, `BEAM_SEARCH`). A
//! measurement, not a promise of time: it asserts the recall the fixed space gives at the shipped
//! beam. The numbers are in the crate's notes (cw4-5, cw5-1).
//!
//! The port counts its reads: in the Store each read of a list or a vector is a decoded row, so the
//! vectors a search reads, against the size of the space, say where the graph can be faster than
//! the scan on any machine. Both paths copy every vector they read, the stand-in for a decode.

use crate::index::vector_graph::{BEAM_SEARCH, GraphChange, GraphRead, Node, Sizes, insert, search};
use leaf_analyzer::distance::PreparedCosine;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// The graph in maps, filled as the store would fill it, with a count of the lists and the vectors
/// read.
#[derive(Default)]
struct InMemory {
    lists: BTreeMap<Node, Vec<Node>>,
    vectors: BTreeMap<Node, Vec<f32>>,
    entry: Option<Node>,
    lists_read: Cell<usize>,
    vectors_read: Cell<usize>,
}
impl GraphRead for InMemory {
    fn neighbours(&self, node: &[u8]) -> Option<Vec<Node>> {
        self.lists_read.set(self.lists_read.get() + 1);
        self.lists.get(node).cloned()
    }
    fn vector(&self, node: &[u8]) -> Option<Vec<f32>> {
        self.vectors_read.set(self.vectors_read.get() + 1);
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

/// The recall the fixed space of 5,000 and of 20,000 gives at the shipped beam, less a margin: a
/// change of the kernel that loses nearest rows fails here (measured 1.000 and 0.996).
const RECALL_AT_LEAST: f64 = 0.98;

/// One search's figures at one beam: the recall at ten against the scan, the time of a graph
/// search, and the lists and vectors it read.
struct Figures {
    recall: f64,
    graph: Duration,
    lists: usize,
    vectors: usize,
}

fn add(graph: &mut InMemory, numbers: &mut Numbers, from: usize, to: usize) {
    for i in from..to {
        let node = (i as u32).to_be_bytes().to_vec();
        let vector = numbers.vector(DIMENSIONS);
        graph.vectors.insert(node.clone(), vector.clone());
        let change = insert(graph, Sizes::DEFAULT, &node, &vector);
        graph.apply(change);
    }
}

/// The scan's ten nearest: every vector read (copied, as a decode would) and compared, then sorted.
fn scan(graph: &InMemory, query: &[f32]) -> Vec<Node> {
    let prepared = PreparedCosine::new(query);
    let mut all: Vec<(f32, &Node)> = graph.vectors.iter().map(|(n, v)| (prepared.distance(&black_box(v.clone())), n)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    all.into_iter().take(NEAREST).map(|(_, n)| n.clone()).collect()
}

/// For each of [`QUERIES`] queries (the same ones for every beam): the graph's ten nearest at each
/// beam of `beams` against the scan's. Gives the figures per beam and the time of one scan.
fn measure_beams(graph: &InMemory, seed: u64, beams: &[usize]) -> (Vec<Figures>, Duration) {
    let mut numbers = Numbers(seed);
    let queries: Vec<Vec<f32>> = (0..QUERIES).map(|_| numbers.vector(DIMENSIONS)).collect();
    let started = Instant::now();
    let exact: Vec<Vec<Node>> = queries.iter().map(|q| scan(graph, q)).collect();
    let by_scan = started.elapsed() / QUERIES as u32;
    let figures = beams
        .iter()
        .map(|&beam| {
            graph.lists_read.set(0);
            graph.vectors_read.set(0);
            let (mut found, mut time) = (0usize, Duration::ZERO);
            for (query, exact) in queries.iter().zip(&exact) {
                let started = Instant::now();
                let near: Vec<Node> = search(graph, query, beam, &mut |_| true).into_iter().take(NEAREST).map(|(n, _)| n).collect();
                time += started.elapsed();
                found += near.iter().filter(|n| exact.contains(n)).count();
            }
            Figures {
                recall: found as f64 / (QUERIES * NEAREST) as f64,
                graph: time / QUERIES as u32,
                lists: graph.lists_read.get() / QUERIES,
                vectors: graph.vectors_read.get() / QUERIES,
            }
        })
        .collect();
    (figures, by_scan)
}

fn report(size: usize) {
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
    let mut graph = InMemory::default();
    add(&mut graph, &mut numbers, 0, size);
    let (figures, scan) = measure_beams(&graph, numbers.0, &[BEAM_SEARCH]);
    let f = &figures[0];
    eprintln!(
        "space of {size} random vectors of {DIMENSIONS}: recall at {NEAREST} {:.3}; one search by the graph {:?} ({} lists, {} vectors read), by the scan {scan:?}",
        f.recall, f.graph, f.lists, f.vectors
    );
    assert!(f.recall >= RECALL_AT_LEAST, "the recall at the shipped beam is {} (at least {RECALL_AT_LEAST})", f.recall);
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

/// Where the crossing is: one space grown from 1,000 to 50,000 random vectors, and at each size the
/// graph at the shipped beam and at narrower ones against the scan. Prints one line per size and
/// beam; asserts nothing (the numbers are in the notes, cw5-1).
#[test]
#[ignore = "a measurement of minutes in a release build: run with --release --ignored --nocapture"]
fn the_size_from_which_one_search_by_the_graph_is_faster_than_the_scan() {
    let sizes = [1_000, 2_000, 5_000, 10_000, 20_000, 50_000];
    let beams = [BEAM_SEARCH, 64, 32, 16];
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
    let mut graph = InMemory::default();
    let mut have = 0;
    for size in sizes {
        let started = Instant::now();
        add(&mut graph, &mut numbers, have, size);
        have = size;
        let built = started.elapsed();
        let (figures, scan) = measure_beams(&graph, 0x2545_f491_4f6c_dd1d ^ size as u64, &beams);
        for (beam, f) in beams.iter().zip(figures) {
            eprintln!(
                "size {size:>6} beam {beam:>3}: recall {:.3}; graph {:>9.3?} ({:>5} lists, {:>5} vectors read); scan {:>9.3?}; built in {built:.1?}",
                f.recall, f.graph, f.lists, f.vectors, scan
            );
        }
    }
}
