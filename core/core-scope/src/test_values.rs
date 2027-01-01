//! Small random values for the property tests of this crate: places over two worlds, sights and
//! rows at every band, the sealed one included.

use crate::audience::Shown;
use crate::reader::{Proved, reader_scope};
use crate::route::{Route, Sorted};
use crate::{Actor, ActorKind, Axis, Moment, Place, ScopeValue, Sight, Window, level, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::store::{Batch, Expected, Row, RowKey, Stamp, View, Want};
use proptest::prelude::*;
use std::collections::BTreeMap;

const P: Purpose = Purpose::new("test.scope.values");
pub fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
/// A person who acts, by their id (a fixture looks its id up at the call).
pub fn human(who: Id) -> Actor {
    Actor { who, kind: ActorKind::Human }
}
/// A person who moves a roster as the Gate proves them in the fold: no other standing, nothing
/// before the act, the Setting for an agent's own join off, nobody erased or let back in.
pub fn person(who: Id) -> crate::acts::Mover<'static> {
    crate::acts::Mover { before: &[], who, kind: ActorKind::Human, standing: crate::VaultStanding::Other, agent_joins_by_itself: false, erased: None, let_back_in: None, implicit_member: None }
}
fn axis(kind: &str, n: u8) -> Axis {
    if n == 0 { Axis::Whole } else { Axis::One(id(&format!("{kind}{n}"))) }
}
pub fn place() -> impl Strategy<Value = Place> {
    (0..2u8, 0..2u8, 0..2u8, 0..3u8).prop_map(|(w, f, r, p)| Place {
        world: id(&format!("w{w}")),
        facet: axis("f", f),
        relationship: axis("r", r),
        project: axis("p", p),
    })
}
pub fn band() -> impl Strategy<Value = u8> {
    prop_oneof![0..=level::RESTRICTED, Just(level::SEALED)]
}
pub fn sight() -> impl Strategy<Value = Sight> {
    (place(), proptest::option::of(0..40u64), proptest::option::of(0..40u64), band())
        .prop_map(|(place, from, until, floor)| Sight { place, window: Window { from: from.map(Moment), until: until.map(Moment) }, floor })
}
pub fn shown() -> impl Strategy<Value = Shown> {
    (0..1000u32, place(), 0..40u64, band()).prop_map(|(n, place, written, level)| Shown { row: id(&format!("row{n}")), place, written: Moment(written), level })
}
/// The scope of someone who is no Owner, from proved sights.
pub fn value(who: &str, sights: &[Sight]) -> ScopeValue {
    reader_scope(id(who), Moment(50), Proved::Sights(sights))
}

// Route::check and check_all return the first violation. Group checks give
// an outside row priority, even if a different row first crossed the floor.
pub fn assert_partition(route: &Route, rows: &[Shown]) -> Result<Vec<Name>, TestCaseError> {
    let mut sorted = Sorted::default();
    let mut failures = Vec::new();
    for row in rows {
        let ceiling = route.carries.iter().filter(|c| row.place.is_inside(&c.bound)).map(|c| c.floor).max();
        let failure = match ceiling {
            None => Some(words::ROUTE_OUTSIDE),
            Some(max) if row.level > max => Some(words::ROUTE_LEVEL),
            Some(_) => None,
        };
        let checked = route.check(&row.place, row.level).err().map(|e| e.word);
        prop_assert_eq!(&checked, &failure);
        prop_assert_eq!(route.may_carry(&row.place, row.level), failure.is_none());
        if let Some(word) = failure {
            failures.push(word);
            sorted.withheld.push(row.row);
        } else {
            sorted.travels.push(row.row);
        }
    }
    prop_assert_eq!(route.sort(rows), sorted);
    let first = route.check_all(rows).err().map(|e| e.word);
    prop_assert_eq!(first.as_ref(), failures.first());
    Ok(failures)
}

// Scope depends on core-rows, below the Store. The fixture checks every write
// against the row version the projection read.
#[derive(Default, Debug, PartialEq)]
pub struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter()
            .filter(|(k, _)| k.table == *table && k.key.starts_with(prefix))
            .map(|(k, row)| (k.key.clone(), row.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        0
    }
}

impl Rows {
    pub fn applied(mut self, batch: Batch) -> Self {
        assert_eq!(batch.expects.len(), batch.wants.len());
        for e in batch.expects {
            let pinned = self.0.get(&e.key).map_or(Expected::Absent, |r| Expected::Version(r.version()));
            assert_eq!(e.is, pinned, "{:?}", e.key);
        }
        let stamp = Stamp { who: id("fold"), when: Moment(9), basis: id("commit"), machine: id("machine") };
        for want in batch.wants {
            match want {
                Want::Put(draft) => {
                    let (key, row) = draft.stamped(&stamp);
                    self.0.insert(key, row);
                }
                Want::Delete(key) => {
                    self.0.remove(&key);
                }
                Want::Owe { .. } => panic!("roster projection owes no work"),
            }
        }
        self
    }
}
