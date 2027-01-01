//! Compare public graph searches to a full distance ordering. The ignored
//! measurements clone each vector to stand in for decoding a store row.

use crate::index::vector_graph::{BEAM_SEARCH, GraphChange, GraphRead, Node, Sizes, delete, insert, search};
use leaf_analyzer::distance::PreparedCosine;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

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
    fn put(&mut self, sizes: Sizes, node: Node, vector: Vec<f32>) {
        self.vectors.insert(node.clone(), vector.clone());
        self.apply(insert(self, sizes, &node, &vector));
    }
    fn take(&mut self, node: u16) {
        let key = node.to_be_bytes();
        self.apply(delete(self, &key));
        self.vectors.remove(key.as_slice());
    }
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
pub(super) struct Numbers(u64);
impl Numbers {
    pub(super) fn seeded() -> Self {
        Self(0x9e37_79b9_7f4a_7c15)
    }
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
    pub(super) fn vector(&mut self, dimensions: usize) -> Vec<f32> {
        (0..dimensions).map(|_| self.next()).collect()
    }
}

const DIMENSIONS: usize = 64;
const QUERIES: usize = 50;
const NEAREST: usize = 10;

/// The recall the fixed space of 5,000 and of 20,000 gives at the shipped beam, less a margin: a
/// change of the kernel that loses nearest rows fails here (measured 1.000 and 0.996).
const RECALL_AT_LEAST: f64 = 0.98;

struct Figures {
    recall: f64,
    graph: Duration,
    lists: usize,
    vectors: usize,
}

fn add(graph: &mut InMemory, numbers: &mut Numbers, from: usize, to: usize) {
    for i in from..to {
        let node = (i as u32).to_be_bytes().to_vec();
        graph.put(Sizes::DEFAULT, node, numbers.vector(DIMENSIONS));
    }
}

fn scan(graph: &InMemory, query: &[f32], accept: impl Fn(&[u8]) -> bool) -> Vec<Node> {
    let distance = PreparedCosine::new(query);
    let mut exact: Vec<_> = graph
        .vectors
        .iter()
        .filter(|(key, _)| accept(key))
        .map(|(key, v)| (distance.distance(&black_box(v.clone())), key))
        .collect();
    exact.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    exact
        .into_iter()
        .take(NEAREST)
        .map(|(_, key)| key.clone())
        .collect()
}

const SMALL: Sizes = Sizes {
    neighbours_max: 8,
    beam_insert: 100,
};

/// Vectors on a quarter circle, by a fixed rule: no random number.
fn point(i: u16) -> Vec<f32> {
    let angle = (u32::from(i) * 37 % 300) as f32 / 300.0 * std::f32::consts::FRAC_PI_2;
    vec![angle.cos(), angle.sin(), f32::from(i % 7) / 50.0]
}
fn graph(nodes: u16) -> InMemory {
    let mut g = InMemory::default();
    (0..nodes).for_each(|i| g.put(SMALL, i.to_be_bytes().to_vec(), point(i)));
    g
}

fn check_search(graph: &InMemory, query: &[f32], accept: impl Fn(&[u8]) -> bool) {
    let found = search(graph, query, BEAM_SEARCH, &mut |node| accept(node));
    assert!(found.len() >= NEAREST);
    let distance = PreparedCosine::new(query);
    for (node, score) in &found {
        assert!(accept(node));
        assert_eq!(*score, distance.distance(&graph.vectors[node]));
    }
    let keys: Vec<_> = found.into_iter().take(NEAREST).map(|(n, _)| n).collect();
    assert_eq!(keys, scan(graph, query, accept));
}

#[test]
fn a_search_of_the_graph_finds_what_a_scan_of_every_vector_finds_and_links_go_both_ways() {
    let g = graph(100);
    assert_eq!(g.lists.len(), 100);
    for (node, list) in &g.lists {
        assert!(list.len() <= SMALL.neighbours_max && !list.contains(node));
        for other in list {
            assert!(
                g.lists[other].contains(node) || g.lists[node].len() == 1,
                "a link is held from both sides, or it is a node's only way out"
            );
        }
    }
    for q in [3u16, 50, 99] {
        check_search(&g, &point(q * 11), |_| true);
    }
    assert_eq!(
        graph(100).lists,
        g.lists,
        "the same inserts in the same order make the same graph"
    );
    assert!(
        search(&InMemory::default(), &point(1), BEAM_SEARCH, &mut |_| true).is_empty(),
        "an empty graph gives none"
    );
}

#[test]
fn a_node_that_is_not_admitted_is_never_given_and_moves_no_distance() {
    let g = graph(100);
    let query = point(42);
    let even = |n: &[u8]| u16::from_be_bytes([n[0], n[1]]) % 2 == 0;
    check_search(&g, &query, even);
}

#[test]
fn a_deleted_node_is_in_no_list_and_never_found_and_the_last_delete_empties_the_graph() {
    let mut g = graph(90);
    let entry = g.entry.clone().unwrap();
    let gone = u16::from_be_bytes([entry[0], entry[1]]);
    g.take(gone);
    g.take(57);
    let next = g.entry.as_ref().unwrap();
    assert_ne!(next, &entry);
    assert!(g.lists.contains_key(next));
    for dead in [entry, 57u16.to_be_bytes().to_vec()] {
        assert!(!g.lists.contains_key(&dead) && g.lists.values().all(|list| !list.contains(&dead)));
        assert!(
            search(&g, &point(57), BEAM_SEARCH, &mut |_| true)
                .iter()
                .all(|(n, _)| *n != dead)
        );
    }
    check_search(&g, &point(57), |_| true);
    assert_eq!(
        delete(&g, b"no such node"),
        GraphChange::default(),
        "a node the graph does not hold changes nothing"
    );
    (0..90).for_each(|i| g.take(i));
    assert!(g.lists.is_empty() && g.entry.is_none());
}

fn measure_beams(graph: &InMemory, seed: u64, beams: &[usize]) -> (Vec<Figures>, Duration) {
    let mut numbers = Numbers(seed);
    let queries: Vec<Vec<f32>> = (0..QUERIES).map(|_| numbers.vector(DIMENSIONS)).collect();
    let started = Instant::now();
    let exact: Vec<Vec<Node>> = queries.iter().map(|q| scan(graph, q, |_| true)).collect();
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
    let mut numbers = Numbers::seeded();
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

#[test]
#[ignore = "a measurement of minutes in a release build: run with --release --ignored --nocapture"]
fn the_size_from_which_one_search_by_the_graph_is_faster_than_the_scan() {
    let sizes = [1_000, 2_000, 5_000, 10_000, 20_000, 50_000];
    let beams = [BEAM_SEARCH, 64, 32, 16];
    let mut numbers = Numbers::seeded();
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
