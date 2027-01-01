// PORTED FROM crates/oneiron/src/hnsw/ (insert.rs, search.rs, delete.rs, storage.rs) @ fc850abbb26
//! The vector graph kernel: the old engine's neighbour graph (insert, search, delete) as values in
//! and a change out, behind a narrow port. One graph holds the vectors of ONE embedding space: a
//! node is a row's vector, its list names the nodes nearest to it, links go both ways, and a search
//! walks from the entry point towards the query with a beam.
//!
//! The kernel reads through [`GraphRead`] and answers with a [`GraphChange`]; it holds no store,
//! starts nothing and writes nothing. Every tie is broken by the node's key, so the same inserts
//! in the same order make the same graph on every machine.
//!
//! It serves through `super::vector::score`, the vector leg of the one search, over the rows of
//! `super::vector_rows` (the crate's notes, third run of the core wave, cw3-1 to cw3-6).

use leaf_analyzer::distance::PreparedCosine;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashSet};

/// A node of the graph: the encoded key of the row the vector is of.
pub type Node = Vec<u8>;

/// The sizes of a graph, handed in: the most neighbours a node keeps, and the beam of an insert's
/// search for its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes {
    pub neighbours_max: usize,
    pub beam_insert: usize,
}

impl Sizes {
    /// The old engine's defaults.
    pub const DEFAULT: Sizes = Sizes { neighbours_max: 64, beam_insert: 200 };
}

/// The beam of a search (the old engine's default).
pub const BEAM_SEARCH: usize = 128;

/// What the kernel reads of one embedding space's graph.
pub trait GraphRead {
    /// The neighbours of a node; `None` when the graph holds no such node.
    fn neighbours(&self, node: &[u8]) -> Option<Vec<Node>>;
    /// The vector of a node; `None` when it is gone (a search steps over such a node).
    fn vector(&self, node: &[u8]) -> Option<Vec<f32>>;
    /// Cosine distance from `prepared` to `node`'s vector without cloning the vector when cached.
    fn distance(&self, node: &[u8], prepared: &PreparedCosine) -> Option<f32> {
        self.vector(node).map(|vector| prepared.distance(&vector))
    }
    /// Where every search starts; `None` for an empty graph.
    fn entry(&self) -> Option<Node>;
    /// Any node other than `node`, the same one on every machine (the first by key).
    fn first_node_but(&self, node: &[u8]) -> Option<Node>;
}

/// What an insert or a delete changes: the neighbour lists to write (`None`: the node goes), and
/// the entry point when it moved (`Some(None)`: the graph is empty).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphChange {
    pub lists: BTreeMap<Node, Option<Vec<Node>>>,
    pub entry: Option<Option<Node>>,
}

/// A node at a distance, ordered by the distance and then by the node's key.
#[derive(Clone, Debug, PartialEq)]
struct Near(f32, Node);
impl Eq for Near {}
impl Ord for Near {
    fn cmp(&self, other: &Near) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0).then_with(|| self.1.cmp(&other.1))
    }
}
impl PartialOrd for Near {
    fn partial_cmp(&self, other: &Near) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The graph as an operation sees it: the port, under the lists the operation has changed so far.
struct Working<'a> {
    read: &'a dyn GraphRead,
    change: GraphChange,
}

impl Working<'_> {
    fn neighbours(&self, node: &[u8]) -> Option<Vec<Node>> {
        match self.change.lists.get(node) {
            Some(changed) => changed.clone(),
            None => self.read.neighbours(node),
        }
    }
    fn entry(&self) -> Option<Node> {
        self.change.entry.clone().unwrap_or_else(|| self.read.entry())
    }
    fn write(&mut self, node: &[u8], list: Vec<Node>) {
        self.change.lists.insert(node.to_vec(), Some(list));
    }
}

/// The beam: a best-first walk from `entry` towards `query`, at most `beam` nodes kept. Gives the
/// kept nodes that `accept` admits, nearest first, each with its cosine distance. A node that is
/// not admitted is walked over and never given: the walk's reach is the whole graph's, the answer
/// is the reader's.
fn beam(
    neighbours: &dyn Fn(&[u8]) -> Option<Vec<Node>>,
    read: &dyn GraphRead,
    query: &[f32],
    entry: Node,
    beam: usize,
    accept: &mut dyn FnMut(&[u8]) -> bool,
) -> Vec<(Node, f32)> {
    let beam = beam.max(1);
    let prepared = PreparedCosine::new(query);
    let Some(entry_distance) = read.distance(&entry, &prepared) else { return Vec::new() };
    let first = Near(entry_distance, entry.clone());
    let mut visited: HashSet<Node> = HashSet::from([entry.clone()]);
    let mut candidates: BinaryHeap<Reverse<Near>> = BinaryHeap::from([Reverse(first.clone())]);
    let mut kept: BinaryHeap<Near> = BinaryHeap::from([first.clone()]);
    let mut given: BinaryHeap<Near> = BinaryHeap::new();
    if accept(&entry) {
        given.push(first);
    }
    while let Some(Reverse(current)) = candidates.pop() {
        let worst = kept.peek().map_or(f32::INFINITY, |n| n.0);
        if kept.len() >= beam && current.0 > worst {
            break;
        }
        for next in neighbours(&current.1).unwrap_or_default() {
            if !visited.insert(next.clone()) {
                continue;
            }
            let Some(distance) = read.distance(&next, &prepared) else { continue };
            let near = Near(distance, next);
            if (given.len() < beam || near.0 < given.peek().map_or(f32::INFINITY, |n| n.0)) && accept(&near.1) {
                given.push(near.clone());
                if given.len() > beam {
                    given.pop();
                }
            }
            if kept.len() < beam || near.0 < kept.peek().map_or(f32::INFINITY, |n| n.0) {
                candidates.push(Reverse(near.clone()));
                kept.push(near);
                if kept.len() > beam {
                    kept.pop();
                }
            }
        }
    }
    given.into_sorted_vec().into_iter().map(|Near(distance, node)| (node, distance)).collect()
}

/// The nodes nearest to `query` that `accept` admits, nearest first, with their cosine distances:
/// at most `beam` of them. An empty graph gives none.
pub fn search(read: &dyn GraphRead, query: &[f32], beam_width: usize, accept: &mut dyn FnMut(&[u8]) -> bool) -> Vec<(Node, f32)> {
    match read.entry() {
        Some(entry) => beam(&|node| read.neighbours(node), read, query, entry, beam_width, accept),
        None => Vec::new(),
    }
}

/// Puts `node` with `vector` into the graph: its list is the `sizes.neighbours_max` nearest nodes a
/// beam of `sizes.beam_insert` finds, and each of them links back. A neighbour whose list grows over
/// the most keeps its nearest (a node whose only link it is stays first) and the dropped links are
/// taken out on both sides. A node already there is taken out and put again. The port already gives
/// `node`'s vector when this is called (the vector is stored before its node is linked).
pub fn insert(read: &dyn GraphRead, sizes: Sizes, node: &[u8], vector: &[f32]) -> GraphChange {
    let mut working = Working { read, change: GraphChange::default() };
    if read.neighbours(node).is_some() {
        remove(&mut working, node);
    }
    let Some(entry) = working.entry() else {
        working.write(node, Vec::new());
        working.change.entry = Some(Some(node.to_vec()));
        return working.change;
    };
    let nearest = beam(&|n| working.neighbours(n), read, vector, entry, sizes.beam_insert, &mut |_| true);
    let selected: Vec<Node> = nearest.into_iter().map(|(n, _)| n).filter(|n| n.as_slice() != node).take(sizes.neighbours_max).collect();
    working.write(node, selected.clone());
    for neighbour in &selected {
        let mut list = working.neighbours(neighbour).unwrap_or_default();
        if !list.iter().any(|n| n.as_slice() == node) {
            list.push(node.to_vec());
        }
        if list.len() > sizes.neighbours_max {
            let kept = pruned(&working, sizes.neighbours_max, neighbour, &list);
            for dropped in list.iter().filter(|n| !kept.contains(n)) {
                // The dropped node lets go of this one too, unless it is its only link: then it keeps
                // the one way out it has.
                let theirs = working.neighbours(dropped).unwrap_or_default();
                if theirs.len() > 1 && theirs.contains(neighbour) {
                    working.write(dropped, theirs.into_iter().filter(|n| n != neighbour).collect());
                }
            }
            list = kept;
        }
        working.write(neighbour, list);
    }
    working.change
}

/// The `most` of `list` that `node` keeps: first those whose only link is `node` (they would be cut
/// off), then the nearest to `node`'s vector; ties by key.
fn pruned(working: &Working<'_>, most: usize, node: &[u8], list: &[Node]) -> Vec<Node> {
    let Some(vector) = working.read.vector(node) else { return list.iter().take(most).cloned().collect() };
    let prepared = PreparedCosine::new(&vector);
    let mut scored: Vec<(bool, Near)> = list
        .iter()
        .filter(|n| n.as_slice() != node)
        .filter_map(|n| {
            let distance = prepared.distance(&working.read.vector(n)?);
            let only_link = working.neighbours(n).is_some_and(|theirs| theirs.len() == 1 && theirs[0].as_slice() == node);
            Some((!only_link, Near(distance, n.clone())))
        })
        .collect();
    scored.sort();
    scored.dedup();
    scored.into_iter().take(most).map(|(_, Near(_, n))| n).collect()
}

/// Takes `node` out: its list goes, every neighbour lets go of it, and the entry point moves to
/// another node when it was this one. A node the graph does not hold changes nothing.
pub fn delete(read: &dyn GraphRead, node: &[u8]) -> GraphChange {
    let mut working = Working { read, change: GraphChange::default() };
    remove(&mut working, node);
    working.change
}

fn remove(working: &mut Working<'_>, node: &[u8]) {
    let Some(own) = working.neighbours(node) else { return };
    working.change.lists.insert(node.to_vec(), None);
    for neighbour in own {
        if let Some(list) = working.neighbours(&neighbour) {
            working.write(&neighbour, list.into_iter().filter(|n| n.as_slice() != node).collect());
        }
    }
    if working.entry().as_deref() == Some(node) {
        working.change.entry = Some(working.read.first_node_but(node));
    }
}
