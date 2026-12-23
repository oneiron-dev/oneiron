//! The walk of the graph index (medium effort and up): from the seeds to the rows about the entities linked to them.
//! A link is one stored edge between two entities, and the core walks the links, over the rows the reader is given
//! (`MemoryCalls::graph_walk`). Here are the two steps at its ends, which cost no link: from a seed row to its
//! entity, and from an entity the walk reached to the rows about it.

use super::ask::{Gated, PER_SCAN_CAP_FACTOR, is_late, passes_status_gate};
use crate::forms::{Read, Why};
use core_pack_api::CoreCalls;
use core_pack_api::base::Id;
use core_pack_api::rows::memory::{Filter, Seen, TABLE_CLAIM, TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::store::{Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// The rows the walk starts from: the caller's `named` seeds that the reader is given, or the word read's `best`
/// rows when the caller named none. Past the deadline no further seed is asked for.
pub(super) fn seeds(
    core: &dyn CoreCalls,
    view: &dyn View,
    deadline: Option<u64>,
    named: &[RowKey],
    best: Vec<RowKey>,
) -> Vec<RowKey> {
    if named.is_empty() {
        return best;
    }
    let in_time = named.iter().take_while(|_| !is_late(core, deadline, 0));
    let given = |seed: &&RowKey| core.memory().read_row(view, seed).is_some();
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

/// What one walk is asked for: how many links deep, the kinds wanted, the most rows it hands the blend, and the
/// deadline the ask's caller named.
pub(super) struct Walk<'a> {
    pub(super) links: u32,
    pub(super) filter: Filter,
    pub(super) wants: &'a dyn Fn(&RowKey, &Row) -> bool,
    pub(super) limit: usize,
    pub(super) deadline: Option<u64>,
}

impl Walk<'_> {
    /// The rows about the entities the walk reached, each with its entity's weight, heaviest first: the entity's own
    /// row and the claims about it (the seeds' entities are reached too, over no link). A seed row is no find of the
    /// walk that started from it. A claim the status gate keeps out goes to `gated`, as in every read. The rows it
    /// reads end at `limit` times `PER_SCAN_CAP_FACTOR`; stopped there still short of `limit`, it names that ceiling
    /// in `why`. Past the deadline the rows of no further entity are read.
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
        let read_at_most = self.limit.saturating_mul(PER_SCAN_CAP_FACTOR);
        let mut left = read_at_most;
        let mut found = Vec::new();
        for (entity, weight) in memory.graph_walk(view, &entities, self.links) {
            if is_late(core, self.deadline, 0) {
                break;
            }
            let key = RowKey::by_id(TABLE_ENTITY, entity);
            let own = memory.read_row(view, &key).map(|row| Seen { key, row });
            let about = entity.to_stored();
            let claims =
                memory.read_rows_after(view, &TABLE_CLAIM, &self.filter, &about, None, left);
            left = left.saturating_sub(1 + claims.len());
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
                    at_most: u32::try_from(read_at_most).unwrap_or(u32::MAX),
                });
                break;
            }
        }
        found.truncate(self.limit);
        found
    }
}
