//! Local projection of live admitted agents for the house room (`scope.house_agents`).
//!
//! One row, keyed by the house room's id, holding the sorted list of live admitted agent ids in
//! the vault. Stays on one machine (each machine writes it from its own folded `(people, scope)`
//! state); confers no Grant and no access to any other room.

use crate::Place;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::{Batch, RowKey, View};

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

/// Keep the house projection sorted and unique, removing any previous house's row.
pub fn rewrite_rows(view: &dyn View, house_room: Option<(Id, Place)>, agents: &[Id]) -> Batch {
    let projection = house_room.map(|(room, place)| {
        let mut sorted = agents.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        (room, place, crate::encode(&sorted))
    });
    crate::roster_rows::rewrite_table(view, TABLE_HOUSE_AGENTS, KIND_HOUSE_AGENTS, projection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::{Rows, id};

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
        rows = rows.applied(batch);
        assert_eq!(members(&rows, room), [a.min(b), a.max(b)]);
        assert!(contains(&rows, room, &a));
        assert!(contains(&rows, room, &b));
        assert!(!contains(&rows, other_room, &a));
        assert!(rewrite_rows(&rows, Some((room, place)), &[a, b]).is_empty());

        let batch = rewrite_rows(&rows, Some((room, place)), &[b]);
        rows = rows.applied(batch);
        assert!(!contains(&rows, room, &a));
        assert!(contains(&rows, room, &b));

        let batch = rewrite_rows(&rows, None, &[b]);
        rows = rows.applied(batch);
        assert!(!contains(&rows, room, &b));
        assert_eq!(rows, Rows::default());
    }
}
