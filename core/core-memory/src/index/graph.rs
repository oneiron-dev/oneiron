//! The graph: edge entries per indexed row, and a walk with restart from seeds.
//!
//! An edge `(from, to, weight)` of a row is kept twice, once under each node, so a walk reads a
//! node's edges with one prefix scan. The walk follows an edge both ways, each direction of a node
//! normalised by its own weights.

use crate::stored::Body;
use super::{IndexedRow, Narrowing, TABLE_EDGE};
use crate::EntityId;
use core_base::fingerprint::Id;
use core_rows::store::{RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The share of a round's mass sent back to the seeds (the old engine's value in
/// `crates/oneiron/src/ppr_community/bridge.rs`; its walk was handed the share as a value).
// TRIAL[memory-index-8]: the restart share is a constant here; the old walk took it as a value from its caller's configuration, with seed weights, a salience multiplier and edge kinds that Memory's edges do not carry.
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

/// The rows a body's walk stands on and crosses, asked of its reader's own read (`given`): each is
/// read once, however many edges lead to it. With no such read (`super::graph_walk`, whose caller
/// reads what hangs on each node itself) an edge's entry alone says whether it is crossed.
struct Ground<'a> {
    given: Option<&'a dyn Fn(&RowKey) -> bool>,
    asked: BTreeMap<RowKey, bool>,
}

impl Ground<'_> {
    fn holds(&mut self, key: impl FnOnce() -> RowKey) -> bool {
        let Some(given) = self.given else { return true };
        *self.asked.entry(key()).or_insert_with_key(given)
    }
}

/// A scan supplies candidate links, not permission to cross them. `Ground` still
/// requires the current edge row and both ends to be given by the reader's view.
pub type ScanEdges<'a> = dyn Fn(&Id, &mut dyn FnMut(&RowKey, Id, bool, f32)) + 'a;

pub(super) fn scan_edges(view: &dyn View, narrowing: Narrowing<'_>, node: &Id, each: &mut dyn FnMut(&RowKey, Id, bool, f32)) {
    view.scan_in_time(&TABLE_EDGE, &node.to_stored(), &mut |row| {
        let Some(edge) = row.body::<EdgeEntry>() else { return };
        if super::admitted_now(view, narrowing, &edge.of) {
            each(&edge.of.row, edge.other, edge.outward, edge.weight);
        }
    });
}

/// The edges at `node` that the reader may see, in the two groups the walk normalises apart: the
/// edges that leave the node and the edges that enter it, each neighbour with the sum of its weights.
fn neighbours(scan: &ScanEdges<'_>, ground: &mut Ground<'_>, node: &Id) -> [Vec<(Id, f64)>; 2] {
    let mut groups: [BTreeMap<Id, f64>; 2] = [BTreeMap::new(), BTreeMap::new()];
    scan(node, &mut |key, other, outward, weight| {
        if ground.holds(|| key.clone()) && ground.holds(|| crate::entity_key(EntityId(other))) {
            *groups[usize::from(outward)].entry(other).or_default() += f64::from(weight);
        }
    });
    groups.map(|group| group.into_iter().collect())
}

// PORTED FROM crates/oneiron/src/ppr/walk.rs @ fc850abbb26
/// A walk with restart from the seeds, in rounds (the old engine's round maths). The seeds start
/// with the whole mass in equal shares. In each round a node sends `1 - RESTART` of its mass along
/// the edges that leave it, in proportion to their weights, and the same again along the edges that
/// enter it (each direction is normalised by its own sum of weights); `RESTART` of the round's whole
/// mass goes back to the seeds. A node's weight is the mass that reached it over all rounds, its
/// start included. An edge the reader may not see adds no weight to any sum, so the walk is the one
/// it would be without it. Deterministic: every map is ordered and every sum is taken in that order.
///
/// A body's walk (`given`) also asks for the rows themselves. An entry carries the marks its edge was
/// written with and nothing of who reads either end, so it can stand where the reader is not given
/// the edge's own row (a holders list, a readers field) or the entity at its other end (held,
/// archived since). Such an edge is not crossed, and a seed that is not given starts nothing.
///
/// Past the act's deadline it walks from no further node ([`View::past_deadline`]): the nodes reached by then are the
/// answer, each with the mass that had reached it.
pub(super) fn walk(
    view: &dyn View,
    scan: &ScanEdges<'_>,
    given: Option<&dyn Fn(&RowKey) -> bool>,
    seeds: &[Id],
    steps: u32,
) -> Vec<(Id, f32)> {
    let mut ground = Ground { given, asked: BTreeMap::new() };
    let mut stands = |seed: &Id| ground.holds(|| crate::entity_key(EntityId(*seed)));
    let in_time = seeds.iter().enumerate().take_while(|(looked, _)| view.has_time_for(*looked));
    let seeds: BTreeSet<Id> = in_time.map(|(_, seed)| *seed).filter(|seed| stands(seed)).collect();
    if seeds.is_empty() {
        return Vec::new();
    }
    let share = 1.0 / seeds.len() as f64;
    let mut adjacency: BTreeMap<Id, [Vec<(Id, f64)>; 2]> = BTreeMap::new();
    let mut frontier: BTreeMap<Id, f64> = seeds.iter().map(|s| (*s, share)).collect();
    let mut reached = frontier.clone();
    for _ in 0..steps.min(WALK_STEPS_MAX) {
        let whole: f64 = frontier.values().sum();
        let mut next: BTreeMap<Id, f64> = BTreeMap::new();
        let mut walked = 0;
        for (node, mass) in &frontier {
            if view.past_deadline() {
                break;
            }
            walked += 1;
            let around = || neighbours(scan, &mut ground, node);
            for group in adjacency.entry(*node).or_insert_with(around).iter() {
                let strength: f64 = group.iter().map(|(_, w)| w).sum();
                if strength > 0.0 && strength.is_finite() {
                    for (other, w) in group {
                        *next.entry(*other).or_default() += mass * (w / strength) * (1.0 - RESTART);
                    }
                }
            }
        }
        for seed in &seeds {
            *next.entry(*seed).or_default() += whole * RESTART * share;
        }
        for (node, mass) in &next {
            *reached.entry(*node).or_default() += mass;
        }
        if walked < frontier.len() {
            break;
        }
        frontier = next;
    }
    let mut out: Vec<(Id, f32)> = reached.into_iter().filter(|(_, m)| *m > 0.0 && m.is_finite()).map(|(id, m)| (id, m as f32)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
