//! The graph: edge entries per indexed row, and a walk with restart from seeds.
//!
//! An edge `(from, to, weight)` of a row is kept twice, once under each node, so a walk reads a
//! node's edges with one prefix scan. The walk treats edges as going both ways.

use crate::stored::Body;
use super::{IndexedRow, Narrowing, TABLE_EDGE};
use core_base::fingerprint::Id;
use core_rows::store::{RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The share of the walk's mass sent back to the seeds at each step (today's value,
/// `crates/oneiron/src/ppr_community/bridge.rs`).
pub const RESTART: f64 = 0.15;

/// The most steps one walk takes, whatever it is asked for.
pub const WALK_STEPS_MAX: u32 = 64;

/// One edge of one row, as seen from `node`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeEntry {
    pub of: IndexedRow,
    pub node: Id,
    pub other: Id,
    pub weight: f32,
    /// True when the row's edge goes from `node` to `other`.
    pub outward: bool,
}

/// The key of an edge entry: the node, the other node, the direction, the encoded row key.
pub fn edge_key(node: &Id, other: &Id, outward: bool, row: &[u8]) -> RowKey {
    let mut key = node.to_stored().to_vec();
    key.extend_from_slice(&other.to_stored());
    key.push(u8::from(outward));
    key.extend_from_slice(row);
    RowKey::new(TABLE_EDGE, key)
}

/// The edges of one row as they are indexed: two edges between the same nodes in the same
/// direction are one, with their weights added; an edge from a node to itself, or whose weight is
/// not a positive finite number, is not indexed.
pub(super) fn edges_of(edges: &[(Id, Id, f32)]) -> BTreeMap<(Id, Id), f32> {
    let mut out: BTreeMap<(Id, Id), f32> = BTreeMap::new();
    for (from, to, weight) in edges {
        if from == to || !weight.is_finite() || *weight <= 0.0 {
            continue;
        }
        let w = out.entry((*from, *to)).or_default();
        *w = (*w + weight).min(f32::MAX);
    }
    out
}

/// The neighbours of `node` over edges the reader may see, each with the sum of those weights.
fn neighbours(view: &dyn View, narrowing: Narrowing<'_>, node: &Id) -> Vec<(Id, f64)> {
    let mut out: BTreeMap<Id, f64> = BTreeMap::new();
    for (_, row) in view.scan(&TABLE_EDGE, &node.to_stored()) {
        let Some(edge) = row.body::<EdgeEntry>() else { continue };
        if narrowing.admits(view, &edge.of) {
            *out.entry(edge.other).or_default() += f64::from(edge.weight);
        }
    }
    out.into_iter().collect()
}

/// A walk with restart (personalised PageRank by fixed steps). The seeds share the restart mass
/// equally. At each step every node sends `1 - RESTART` of its mass to its neighbours in
/// proportion to the weights of the edges the reader may see, and the seeds get `RESTART` of the
/// whole mass back; a node with no such edge sends its share back to the seeds. An edge the
/// reader may not see adds no weight anywhere, so the walk is the one it would be without it.
/// Deterministic: every map is ordered and every sum is taken in that order.
pub(super) fn walk(view: &dyn View, narrowing: Narrowing<'_>, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
    let seeds: BTreeSet<Id> = seeds.iter().copied().collect();
    if seeds.is_empty() {
        return Vec::new();
    }
    let share = 1.0 / seeds.len() as f64;
    let mut adjacency: BTreeMap<Id, Vec<(Id, f64)>> = BTreeMap::new();
    let mut mass: BTreeMap<Id, f64> = seeds.iter().map(|s| (*s, share)).collect();
    for _ in 0..steps.min(WALK_STEPS_MAX) {
        let whole: f64 = mass.values().sum();
        let mut back = RESTART * whole;
        let mut next: BTreeMap<Id, f64> = BTreeMap::new();
        for (node, m) in &mass {
            let edges = adjacency.entry(*node).or_insert_with(|| neighbours(view, narrowing, node));
            let total: f64 = edges.iter().map(|(_, w)| w).sum();
            let moving = (1.0 - RESTART) * m;
            if total > 0.0 && total.is_finite() {
                for (other, w) in edges.iter() {
                    *next.entry(*other).or_default() += moving * w / total;
                }
            } else {
                back += moving;
            }
        }
        for seed in &seeds {
            *next.entry(*seed).or_default() += back * share;
        }
        mass = next;
    }
    let mut out: Vec<(Id, f32)> =
        mass.into_iter().filter(|(_, m)| *m > 0.0).map(|(id, m)| (id, m as f32)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
