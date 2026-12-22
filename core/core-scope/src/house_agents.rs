//! Local projection of live admitted agents for the house room (`scope.house_agents`).
//!
//! One row, keyed by the house room's id, holding the sorted list of live admitted agent ids in
//! the vault. Stays on one machine (each machine writes it from its own folded `(people, scope)`
//! state); confers no Grant and no access to any other room.

use crate::Place;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};

pub const TABLE_HOUSE_AGENTS: Name = Name::new("scope.house_agents");
pub const KIND_HOUSE_AGENTS: Name = Name::new("scope.house_agents");

/// Live admitted agent ids projected for `room`, sorted; empty for any non-house room.
pub fn members(view: &dyn View, room: Id) -> Vec<Id> {
    view.get(&RowKey::by_id(TABLE_HOUSE_AGENTS, room))
        .and_then(|row| row.read::<Vec<Id>>())
        .unwrap_or_default()
}

/// True when `person` is projected as an automatic house-room agent for `room`.
pub fn contains(view: &dyn View, room: Id, person: &Id) -> bool {
    members(view, room).binary_search(person).is_ok()
}

/// Batch making [`TABLE_HOUSE_AGENTS`] match `(house_room, agents)`.
///
/// Writes nothing when the store already matches (including when there is no house room and no
/// projected row exists).
pub fn rewrite_rows(view: &dyn View, house_room: Option<(Id, Place)>, agents: &[Id]) -> Batch {
    let mut batch = Batch::new();
    let wanted_key = house_room.map(|(room, _)| RowKey::by_id(TABLE_HOUSE_AGENTS, room));
    for (raw_key, row) in view.scan(&TABLE_HOUSE_AGENTS, b"") {
        let key = RowKey::new(TABLE_HOUSE_AGENTS, raw_key);
        if wanted_key.as_ref() != Some(&key) {
            batch = batch
                .expect(key.clone(), Expected::Version(row.version()))
                .delete(key);
        }
    }
    let Some((room, place)) = house_room else {
        return batch;
    };
    let mut sorted = agents.to_vec();
    sorted.sort();
    sorted.dedup();
    let key = RowKey::by_id(TABLE_HOUSE_AGENTS, room);
    let draft = Draft::of(key.clone(), KIND_HOUSE_AGENTS, place, &sorted);
    match view.get(&key) {
        Some(row)
            if row.kind == draft.kind && row.place == draft.place && row.body == draft.body =>
        {
            batch
        }
        Some(row) => batch
            .expect(key, Expected::Version(row.version()))
            .put(draft),
        None => batch.expect(key, Expected::Absent).put(draft),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Moment;
    use core_rows::store::{Row, Stamp, Want};
    use std::collections::BTreeMap;

    const P: Purpose = Purpose::new("test.scope.house_agents");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[derive(Default)]
    struct Rows(BTreeMap<RowKey, Row>);

    impl Rows {
        fn apply(&mut self, batch: Batch) {
            let stamp = Stamp {
                who: id("owner"),
                when: Moment(1),
                basis: id("basis"),
                machine: id("machine"),
            };
            for op in batch.wants {
                match op {
                    Want::Put(draft) => {
                        let (k, r) = draft.stamped(&stamp);
                        self.0.insert(k, r);
                    }
                    Want::Delete(key) => {
                        self.0.remove(&key);
                    }
                    Want::Owe { .. } => {}
                }
            }
        }
    }

    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0
                .iter()
                .filter(|(k, _)| k.table == *table && k.key.starts_with(prefix))
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }
        fn seq(&self) -> u64 {
            1
        }
    }

    #[test]
    fn rewrite_rows_projects_sorted_agents_is_idempotent_and_clears_when_absent() {
        let place = Place::whole_world(id("house-world"));
        let room = id("house-room");
        let other_room = id("other-room");
        let a = id("agent-a");
        let b = id("agent-b");

        let mut rows = Rows::default();
        assert!(rewrite_rows(&rows, None, &[a]).is_empty());

        let batch = rewrite_rows(&rows, Some((room, place)), &[b, a, b]);
        assert!(!batch.is_empty());
        rows.apply(batch);
        assert!(contains(&rows, room, &a));
        assert!(contains(&rows, room, &b));
        assert!(!contains(&rows, other_room, &a));
        assert!(rewrite_rows(&rows, Some((room, place)), &[a, b]).is_empty());

        let batch = rewrite_rows(&rows, Some((room, place)), &[b]);
        rows.apply(batch);
        assert!(!contains(&rows, room, &a));
        assert!(contains(&rows, room, &b));

        let batch = rewrite_rows(&rows, None, &[b]);
        rows.apply(batch);
        assert!(!contains(&rows, room, &b));
        assert!(rows.0.is_empty());
    }
}
