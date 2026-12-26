//! The walk of the graph index (medium effort and up): from the seeds to the rows about the entities linked to them.
//! A link is one stored edge between two entities, and the core walks the links, over the rows the reader is given
//! inside the places asked (`MemoryCalls::graph_walk_inside`). Here are the two steps at its ends, which cost no link:
//! from a seed row to its entity, and from an entity the walk reached to the rows about it.

use super::ask::{Gated, is_late, passes_status_gate};
use crate::forms::{Read, Why};
use core_pack_api::CoreCalls;
use core_pack_api::base::Id;
use core_pack_api::rows::memory::{Filter, Seen, TABLE_CLAIM, TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// The rows the walk starts from: the caller's `named` seeds that the reader is given `inside` the places asked (none:
/// everywhere), or the word read's `best` rows when the caller named none. Past the deadline no further seed is asked
/// for.
pub(super) fn seeds(
    core: &dyn CoreCalls,
    view: &dyn View,
    deadline: Option<u64>,
    inside: &[Place],
    named: &[RowKey],
    best: Vec<RowKey>,
) -> Vec<RowKey> {
    if named.is_empty() {
        return best;
    }
    let in_time = named.iter().take_while(|_| !is_late(core, deadline, 0));
    let given = |seed: &&RowKey| {
        let row = core.memory().read_row(view, seed);
        row.is_some_and(|row| row.place.is_inside_one_of(inside))
    };
    in_time.filter(given).cloned().collect()
}

/// The entity of a seed row: an entity's own, a claim's subject. Any other row (a record) has none, and starts
/// nothing.
fn entity_of(seed: &RowKey) -> Option<Id> {
    if seed.table == TABLE_ENTITY {
        return Id::from_stored(&seed.key);
    }
    claim_of_key(seed).map(|(subject, _)| subject.0)
}

/// What one walk is asked for: how many links deep, the places it keeps to (none: everywhere), the kinds wanted, the most
/// rows it hands the blend, the most it goes through to find them, and the deadline the ask's caller named.
pub(super) struct Walk<'a> {
    pub(super) links: u32,
    pub(super) inside: &'a [Place],
    /// What the claims about an entity are read by, one read for each.
    pub(super) filters: Vec<Filter>,
    pub(super) wants: &'a dyn Fn(&RowKey, &Row) -> bool,
    pub(super) limit: usize,
    pub(super) read_at_most: usize,
    pub(super) deadline: Option<u64>,
}

impl Walk<'_> {
    /// The rows about the entities the walk reached, each with its entity's weight, heaviest first: the entity's own
    /// row and the claims about it (the seeds' entities are reached too, over no link). A seed row is no find of the
    /// walk that started from it. A claim the status gate keeps out goes to `gated`, as in every read. The rows it
    /// reads end at `read_at_most`; stopped there short of `limit`, it names that ceiling in `why`.
    /// Past the deadline no further entity or page of claims is read.
    pub(super) fn rows_from(
        &self,
        core: &dyn CoreCalls,
        view: &dyn View,
        seeds: &[RowKey],
        gated: &mut BTreeMap<RowKey, Gated>,
        why: &mut Vec<Why>,
    ) -> Vec<(RowKey, Row, f32)> {
        let memory = core.memory();
        let entities: Vec<Id> = seeds.iter().filter_map(entity_of).collect();
        let started: BTreeSet<&RowKey> = seeds.iter().collect();
        let mut left = self.read_at_most;
        let many_places = self.filters.len() > 1;
        let mut found = Vec::new();
        for (entity, weight) in memory.graph_walk_inside(view, self.inside, &entities, self.links) {
            if left == 0 || is_late(core, self.deadline, 0) {
                break;
            }
            let key = RowKey::by_id(TABLE_ENTITY, entity);
            let own = memory.read_row(view, &key).map(|row| Seen { key, row });
            let about = entity.to_stored();
            let mut claims: Vec<Seen> = Vec::new();
            // Across places, reserve the entity's own read before sharing the rest. A single
            // page keeps its original limit, charging the entity at the end of the page.
            if many_places {
                left -= 1;
            }
            for filter in &self.filters {
                if left == 0 || is_late(core, self.deadline, 0) {
                    break;
                }
                let page = memory.read_rows_after(view, &TABLE_CLAIM, filter, &about, None, left);
                left -= page.len();
                claims.extend(page);
            }
            if many_places {
                // A claim inside two places costs two reads but is a single find.
                claims.sort_by(|a, b| a.key.cmp(&b.key));
                claims.dedup_by(|a, b| a.key == b.key);
            } else {
                left = left.saturating_sub(1);
            }
            for seen in own.into_iter().chain(claims) {
                if !started.contains(&seen.key)
                    && (self.wants)(&seen.key, &seen.row)
                    && passes_status_gate(&seen.key, &seen.row, gated)
                {
                    found.push((seen.key, seen.row, weight));
                }
            }
            if found.len() >= self.limit {
                break;
            }
            if left == 0 {
                why.push(Why::ReadCeiling {
                    read: Read::Walk,
                    at_most: u32::try_from(self.read_at_most).unwrap_or(u32::MAX),
                });
                break;
            }
        }
        found.truncate(self.limit);
        found
    }
}
