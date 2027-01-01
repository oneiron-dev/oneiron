//! The graph: edge entries per indexed row, and a walk with restart from seeds.
//!
//! An edge `(from, to, weight)` of a row is kept twice, once under each node, so a walk reads a
//! node's edges with one prefix scan. By default both directions contribute to one distribution
//! over the distinct neighbours the reader may see.

use crate::stored::Body;
use super::{IndexedRow, Narrowing, TABLE_EDGE};
use crate::{EdgeBody, EntityId};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::{RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, btree_map::Entry};

pub use super::{
    graph_walk, graph_walk_filtered, graph_walk_narrowed, graph_walk_narrowed_by,
    graph_walk_narrowed_by_filtered, graph_walk_narrowed_by_with, graph_walk_narrowed_filtered,
    graph_walk_narrowed_with, graph_walk_shown, graph_walk_shown_filtered, graph_walk_shown_with,
    graph_walk_with,
};

/// Default share of each round's mass sent back to the seeds.
pub const RESTART: f64 = 0.15;

/// The most steps one walk takes, whatever it is asked for.
pub const WALK_STEPS_MAX: u32 = 64;

/// Default maximum number of neighbours expanded from each node.
pub const WALK_DEGREE_CAP: usize = 256;
/// Default minimum mass for expanding a frontier node.
pub const WALK_PRUNE_EPS: f64 = 1e-6;

/// Parameters of a personalised PageRank walk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkOptions {
    /// Share returned to the seeds each round, clamped to `0..=1`. Non-finite uses [`RESTART`].
    pub restart: f64,
    /// Keep this many distinct visible neighbours by combined weight, ties by ascending id.
    pub max_neighbours: usize,
    /// Return smaller frontier masses to the seeds instead of expanding them. Zero disables this.
    pub prune_eps: f64,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            restart: RESTART,
            max_neighbours: WALK_DEGREE_CAP,
            prune_eps: WALK_PRUNE_EPS,
        }
    }
}

/// Which edge directions a graph walk follows from each frontier node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WalkDirection {
    /// Follow both outward (`node -> other`) and inward (`other -> node`) edges (existing default).
    #[default]
    Both,
    /// Follow only outward edges (`node -> other`, i.e., `outward == true`).
    Outward,
    /// Follow only inward edges (`other -> node`, i.e., `outward == false`).
    Inward,
}

/// Optional direction, relation-kind, and per-relation weight filters for a PPR walk.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WalkEdgeFilter<'a> {
    pub direction: WalkDirection,
    /// When `Some(allowed)`, traverse ONLY edges whose `EdgeBody::relation` is in `allowed`.
    /// `Some(&[])` traverses no edges (every node is dangling and returns mass to seeds).
    /// `None` allows all relations (including non-`EdgeBody` synthetic index edges).
    pub relations: Option<&'a [Name]>,
    /// Optional per-relation positive finite weight multipliers (`(relation, factor)`).
    /// If a relation appears in `relation_weights`, its effective edge weight is
    /// `f64::from(weight) * factor` (if repeated in the slice, the last matching entry wins;
    /// a `<= 0.0` or non-finite factor excludes the edge). Unlisted relations keep factor `1.0`.
    pub relation_weights: &'a [(Name, f64)],
}

impl WalkDirection {
    fn follows(self, outward: bool) -> bool {
        match self {
            Self::Both => true,
            Self::Outward => outward,
            Self::Inward => !outward,
        }
    }
}

impl WalkEdgeFilter<'_> {
    fn effective_weight(self, weight: f64, relation: Option<Name>) -> Option<f64> {
        let Some(relation) = relation else {
            return self.relations.is_none().then_some(weight);
        };
        if self.relations.is_some_and(|allowed| !allowed.contains(&relation)) {
            return None;
        }
        let factor = self
            .relation_weights
            .iter()
            .rfind(|(name, _)| name == &relation)
            .map_or(1.0, |(_, factor)| *factor);
        let effective = weight * factor;
        (effective.is_finite() && effective > 0.0).then_some(effective)
    }
}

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

/// Cache the reader's admission of each row separately from its optional relation. With no
/// `given` (`super::graph_walk`), the index scan alone decides admission.
struct Ground<'a> {
    given: Option<&'a dyn Fn(&RowKey) -> bool>,
    asked: BTreeMap<RowKey, bool>,
    relations: BTreeMap<RowKey, Option<Name>>,
}

impl Ground<'_> {
    fn holds(&mut self, key: impl FnOnce() -> RowKey) -> bool {
        let Some(given) = self.given else { return true };
        *self.asked.entry(key()).or_insert_with_key(given)
    }

    /// Cache misses too: a synthetic link has no relation in either direction.
    fn relation_of(&mut self, view: &dyn View, key: &RowKey) -> Option<Name> {
        self.relations
            .entry(key.clone())
            .or_insert_with(|| Some(view.get(key)?.body::<EdgeBody>()?.relation))
            .clone()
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

/// One transition distribution per node. Filter before combining directions and cutting;
/// sum in id order even when the cut had to rank the neighbours by weight.
fn neighbours(
    view: &dyn View,
    scan: &ScanEdges<'_>,
    ground: &mut Ground<'_>,
    node: &Id,
    max_neighbours: usize,
    filter: WalkEdgeFilter<'_>,
) -> Vec<(Id, f64)> {
    if max_neighbours == 0 || matches!(filter.relations, Some([])) {
        return Vec::new();
    }
    let by_relation = filter.relations.is_some() || !filter.relation_weights.is_empty();
    let mut merged = BTreeMap::<Id, f64>::new();
    scan(node, &mut |key, other, outward, weight| {
        if !filter.direction.follows(outward)
            || !weight.is_finite()
            || weight <= 0.0
            || !ground.holds(|| key.clone())
            || !ground.holds(|| crate::entity_key(EntityId(other)))
        {
            return;
        }
        let mut weight = f64::from(weight);
        if by_relation {
            // A cut is sticky: walk_filtered discards this whole adjacency after the scan.
            if view.past_deadline() {
                return;
            }
            let Some(effective) = filter.effective_weight(weight, ground.relation_of(view, key))
            else {
                return;
            };
            weight = effective;
        }
        *merged.entry(other).or_default() += weight;
    });
    let mut around: Vec<_> = merged.into_iter().collect();
    if around.len() > max_neighbours {
        around.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        around.truncate(max_neighbours);
        around.shrink_to_fit();
        around.sort_unstable_by_key(|&(id, _)| id);
    }
    let strength: f64 = around.iter().map(|(_, w)| w).sum();
    if strength <= 0.0 || !strength.is_finite() {
        return Vec::new();
    }
    for (_, weight) in &mut around {
        *weight /= strength;
    }
    around
}

/// Only seeds the reader is given enter either the initial distribution or a restart.
fn seed_weights(
    view: &dyn View,
    ground: &mut Ground<'_>,
    seeds: &[(Id, f64)],
) -> BTreeMap<Id, f64> {
    let mut visible = Vec::new();
    let mut largest = 0.0_f64;
    for (looked, &(seed, weight)) in seeds.iter().enumerate() {
        if !view.has_time_for(looked) {
            break;
        }
        if weight.is_finite()
            && weight > 0.0
            && ground.holds(|| crate::entity_key(EntityId(seed)))
        {
            visible.push((seed, weight));
            largest = largest.max(weight);
        }
    }
    // Scale before adding even duplicate ids: the sum of finite weights can overflow.
    let mut weights = BTreeMap::<Id, f64>::new();
    for (seed, weight) in visible {
        *weights.entry(seed).or_default() += weight / largest;
    }
    let seed_total: f64 = weights.values().sum();
    for weight in weights.values_mut() {
        *weight /= seed_total;
    }
    weights
}

/// The distribution after the requested rounds, not a sum of visits. Each node divides its
/// mass between one cached transition and the seeds. A dangling or pruned node returns it all.
pub(super) fn walk(
    view: &dyn View,
    scan: &ScanEdges<'_>,
    given: Option<&dyn Fn(&RowKey) -> bool>,
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
) -> Vec<(Id, f32)> {
    walk_filtered(view, scan, given, seeds, steps, options, WalkEdgeFilter::default())
}

pub(super) fn walk_filtered(
    view: &dyn View,
    scan: &ScanEdges<'_>,
    given: Option<&dyn Fn(&RowKey) -> bool>,
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
    filter: WalkEdgeFilter<'_>,
) -> Vec<(Id, f32)> {
    let mut ground = Ground {
        given,
        asked: BTreeMap::new(),
        relations: BTreeMap::new(),
    };
    let seed_weights = seed_weights(view, &mut ground, seeds);
    if seed_weights.is_empty() {
        return Vec::new();
    }
    let restart = if options.restart.is_finite() {
        options.restart.clamp(0.0, 1.0)
    } else {
        RESTART
    };
    let prune_eps = if options.prune_eps.is_finite() {
        options.prune_eps.max(0.0)
    } else {
        0.0
    };
    let mut adjacency = BTreeMap::new();
    let mut frontier = seed_weights.clone();
    for round in 0..steps.min(WALK_STEPS_MAX) {
        let mut next = BTreeMap::<Id, f64>::new();
        let mut return_to_seeds = 0.0;
        let mut completed_all = true;
        for (&node, &mass) in &frontier {
            if !completed_all || view.past_deadline() {
                completed_all = false;
                if round > 0 {
                    // Keep the last complete round's frontier untouched.
                    break;
                }
                // Keep round-0 discoveries so far and carry each unexpanded seed's mass in place.
                *next.entry(node).or_default() += mass;
                continue;
            }
            if mass < prune_eps || restart == 1.0 {
                return_to_seeds += mass;
                continue;
            }
            let around = match adjacency.entry(node) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let computed =
                        neighbours(view, scan, &mut ground, &node, options.max_neighbours, filter);
                    if options.max_neighbours > 0 && view.past_deadline() {
                        completed_all = false;
                        if round > 0 {
                            break;
                        }
                        *next.entry(node).or_default() += mass;
                        continue;
                    }
                    entry.insert(computed)
                }
            };
            return_to_seeds += mass * restart;
            let stay = mass * (1.0 - restart);
            if around.is_empty() {
                return_to_seeds += stay;
            } else {
                for &(other, probability) in around.iter() {
                    *next.entry(other).or_default() += stay * probability;
                }
            }
        }
        if !completed_all && round > 0 {
            break;
        }
        if return_to_seeds > 0.0 {
            for (&seed, &share) in &seed_weights {
                *next.entry(seed).or_default() += return_to_seeds * share;
            }
        }
        frontier = next;
        if !completed_all {
            break;
        }
    }
    let mut out: Vec<_> = frontier
        .into_iter()
        .map(|(id, mass)| (id, mass as f32))
        .filter(|(_, mass)| *mass > 0.0 && mass.is_finite())
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
