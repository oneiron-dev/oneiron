//! Where a registered kind stands. A registration has a HOME: one project of a world, or that world outside every
//! project. A company's home is a project, so two companies of one world register one name as two rows: neither
//! bars the other's registration, and neither is read for the other's notes.

use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey, View};

/// The home a place belongs to. A facet or a relationship narrows a place and not its home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Home {
    world: Id,
    project: Axis,
}

impl Home {
    fn of(place: &Place) -> Home {
        Home {
            world: place.world,
            project: place.project,
        }
    }

    /// The key that names this whole home, so it is no other's: the kind's name, a zero byte (never in a name),
    /// the world, a zero byte, and the project (nothing outside every project). A project registers at no other key.
    fn key(self, kind: &str) -> RowKey {
        let project = match self.project {
            Axis::One(project) => project.to_stored().to_vec(),
            Axis::Whole => Vec::new(),
        };
        let world = self.world.to_stored();
        let parts = [kind.as_bytes(), &[0], &world, &[0], &project];
        RowKey::new(kinds::KIND, parts.concat())
    }

    /// The two keys from before a project was in one: the name with the world, and the name alone, which the first
    /// registration of the vault took wherever it was made. The Settings at such a row are kept under its key, so it
    /// keeps that key.
    fn older_keys(self, kind: &str) -> [RowKey; 2] {
        let with_the_world = [kind.as_bytes(), &[0], &self.world.to_stored()].concat();
        [with_the_world, kind.as_bytes().to_vec()].map(|key| RowKey::new(kinds::KIND, key))
    }
}

/// The kind's name in a key of the kinds table, whichever form it has.
pub fn name_of_key(key: &[u8]) -> Option<String> {
    String::from_utf8(key.split(|b| *b == 0).next()?.to_vec()).ok()
}

/// The registration that stands for a kind at `place`, with its key, of those this view shows: the one made at the
/// place's own home, else the one its world made outside every project, else an older one, which stood for the whole
/// vault. What another project registered under its own key is not looked at.
pub fn registration_for(view: &dyn View, kind: &str, place: &Place) -> Option<(RowKey, Row)> {
    let home = Home::of(place);
    let outside = Home {
        project: Axis::Whole,
        ..home
    };
    let at = |key: RowKey| {
        let row = view.get(&key).filter(|row| row.kind == kinds::KIND)?;
        Some((key, row))
    };
    at(home.key(kind)).or_else(|| {
        let [by_world, by_name] = home.older_keys(kind);
        let shown = [outside.key(kind), by_world, by_name].into_iter();
        // The nearest of them; of two as near, the first.
        shown.filter_map(at).min_by_key(|(_, row)| {
            let made_at = Home::of(&row.place);
            (made_at != home, made_at != outside)
        })
    })
}

/// Every registration of `kind` standing for `place`, nearest first: the place's own home, then
/// its world outside every project, then older keys that stood for the whole vault. What another
/// project registered under its own key is not looked at.
pub fn registrations_for(view: &dyn View, kind: &str, place: &Place) -> Vec<(RowKey, Row)> {
    let home = Home::of(place);
    let outside = Home {
        project: Axis::Whole,
        ..home
    };
    let own = home.key(kind);
    let [by_world, by_name] = home.older_keys(kind);
    let keys = [
        Some(own.clone()),
        (home != outside).then(|| outside.key(kind)),
        Some(by_world),
        Some(by_name),
    ];
    let mut rows = Vec::new();
    for key in keys.into_iter().flatten() {
        if let Some(row) = view.get(&key).filter(|row| row.kind == kinds::KIND) {
            rows.push((key, row));
        }
    }
    if rows.len() > 1 {
        rows.sort_by_key(|(key, row)| {
            let made_at = Home::of(&row.place);
            (*key != own, made_at != home, made_at != outside)
        });
    }
    rows
}

/// The registration made at the place's own home: the one that registering there again finds.
pub fn registration_here(view: &dyn View, kind: &str, place: &Place) -> Option<(RowKey, Row)> {
    registration_for(view, kind, place).filter(|(_, row)| Home::of(&row.place) == Home::of(place))
}

/// The key a home's first registration is written at. A project's names the project, whoever registered the name
/// before it. Outside every project it is the name alone while that is free, as it always was, then the name with
/// the world.
pub fn new_key(view: &dyn View, kind: &str, place: &Place) -> RowKey {
    let home = Home::of(place);
    let [by_world, by_name] = home.older_keys(kind);
    let free = |key: &RowKey| home.project == Axis::Whole && view.get(key).is_none();
    let older = [by_name, by_world].into_iter().find(free);
    older.unwrap_or_else(|| home.key(kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::Stamp;
    use proptest::prelude::*;
    use std::collections::{BTreeMap, BTreeSet};

    const KIND: &str = "brief";

    /// A home of the model: one of three worlds, and one of three projects in it or none.
    type At = (u8, Option<u8>);

    fn homes() -> impl Iterator<Item = At> {
        let projects = [None, Some(0), Some(1), Some(2)];
        (0..3).flat_map(move |world| projects.map(|project| (world, project)))
    }

    fn a_project() -> impl Strategy<Value = Option<u8>> {
        proptest::option::of(0..3u8)
    }

    fn id(parts: &[u8]) -> Id {
        Id::of(Purpose::new("notes.project_kind_test"), &[parts])
    }

    fn place((world, project): At) -> Place {
        Place {
            project: project.map_or(Axis::Whole, |project| Axis::One(id(&[world, project]))),
            ..Place::whole_world(id(&[world]))
        }
    }

    /// The stored rows, as a view that shows every one gives them.
    #[derive(Debug, Default)]
    struct Rows(BTreeMap<RowKey, Row>);

    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            unreachable!("a kind is found by its keys, never by a walk of what others registered")
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    impl Rows {
        /// Writes the registration `n` (its body) made at a home.
        fn put(&mut self, key: RowKey, at: At, n: u8) {
            let stamp = Stamp {
                who: id(b"who"),
                when: Moment(0),
                basis: id(b"basis"),
                machine: id(b"machine"),
            };
            let row = Row::new(kinds::KIND, place(at), stamp, vec![n]);
            self.0.insert(key, row);
        }

        fn number(&self, at: At) -> Option<u8> {
            registration_for(self, KIND, &place(at)).map(|(_, row)| row.body[0])
        }
    }

    proptest! {
        /// From any rows of a vault from before a project was in a key (`first` under the name alone, one more in
        /// each other world), through any registrations since: every home reads its own, last as it was registered;
        /// one that made none reads its world's; else an older one, and never another project's own.
        #[test]
        fn a_home_reads_its_own_registration_whoever_else_made_one(
            first in proptest::option::of((0..3u8, a_project())),
            others in proptest::collection::btree_map(0..3u8, a_project(), 0..3),
            since in proptest::collection::vec((0..3u8, a_project()), 0..16),
        ) {
            let (mut rows, mut made) = (Rows::default(), BTreeMap::<At, u8>::new());
            if let Some(first) = first {
                let [_, by_name] = Home::of(&place(first)).older_keys(KIND);
                let elsewhere = others.into_iter().filter(|(world, _)| *world != first.0);
                let by_world = |at| (Home::of(&place(at)).older_keys(KIND)[0].clone(), at);
                for (key, at) in std::iter::once((by_name, first)).chain(elsewhere.map(by_world)) {
                    made.insert(at, 100 + at.0);
                    rows.put(key, at, 100 + at.0);
                }
            }
            for (n, at) in (0..).zip(since) {
                let here = registration_here(&rows, KIND, &place(at)).map(|(key, _)| key);
                prop_assert_eq!(here.is_some(), made.contains_key(&at));
                let key = here.unwrap_or_else(|| new_key(&rows, KIND, &place(at)));
                rows.put(key, at, n);
                made.insert(at, n);
            }
            prop_assert_eq!(rows.0.len(), made.len(), "no home wrote over another's row");
            for at in homes() {
                let nearest = made.get(&at).or_else(|| made.get(&(at.0, None))).copied();
                match nearest {
                    Some(n) => prop_assert_eq!(rows.number(at), Some(n)),
                    None => {
                        let older = Home::of(&place(at)).older_keys(KIND);
                        let stands = older.iter().find(|key| rows.0.contains_key(key));
                        let read = registration_for(&rows, KIND, &place(at)).map(|(key, _)| key);
                        prop_assert_eq!(read.as_ref(), stands);
                    }
                }
            }
        }
    }

    /// Every name with every home, in every form of the key: no two are one, and each gives its name back.
    #[test]
    fn no_key_is_two_homes_and_every_key_gives_its_name_back() {
        let mut keys = BTreeSet::new();
        for kind in ["b", "br", "brief", "brief/x"] {
            for at in homes() {
                let home = Home::of(&place(at));
                let own = home.key(kind);
                let [by_world, by_name] = home.older_keys(kind);
                for key in [&own, &by_world, &by_name] {
                    assert_eq!(name_of_key(&key.key).as_deref(), Some(kind));
                }
                assert!(keys.insert(own), "{kind} at {at:?} has a key of its own");
                if at.1.is_none() {
                    assert!(keys.insert(by_world), "{kind} with the world {}", at.0);
                }
                assert_eq!(
                    keys.insert(by_name),
                    at == (0, None),
                    "the name alone is one key"
                );
            }
        }
    }

    proptest! {
        /// `registrations_for` starts with `registration_for`, returns distinct keys, never
        /// includes another project's modern key, and orders a project's own row ahead of its
        /// world's outside row when both exist.
        #[test]
        fn registrations_for_starts_with_registration_for_and_walks_home_before_world(
            first in proptest::option::of((0..3u8, a_project())),
            others in proptest::collection::btree_map(0..3u8, a_project(), 0..3),
            since in proptest::collection::vec((0..3u8, a_project()), 0..16),
        ) {
            let (mut rows, mut made) = (Rows::default(), BTreeMap::<At, u8>::new());
            if let Some(first) = first {
                let [_, by_name] = Home::of(&place(first)).older_keys(KIND);
                let elsewhere = others.into_iter().filter(|(world, _)| *world != first.0);
                let by_world = |at| (Home::of(&place(at)).older_keys(KIND)[0].clone(), at);
                for (key, at) in std::iter::once((by_name, first)).chain(elsewhere.map(by_world)) {
                    made.insert(at, 100 + at.0);
                    rows.put(key, at, 100 + at.0);
                }
            }
            for (n, at) in (0..).zip(since) {
                let here = registration_here(&rows, KIND, &place(at)).map(|(key, _)| key);
                let key = here.unwrap_or_else(|| new_key(&rows, KIND, &place(at)));
                rows.put(key, at, n);
                made.insert(at, n);
            }
            for at in homes() {
                let p = place(at);
                let all = registrations_for(&rows, KIND, &p);
                let head = registration_for(&rows, KIND, &p);
                prop_assert_eq!(all.first(), head.as_ref());
                let unique: BTreeSet<&RowKey> = all.iter().map(|(k, _)| k).collect();
                prop_assert_eq!(unique.len(), all.len(), "no duplicate registration keys");
                if at.1.is_some()
                    && let (Some(&own_n), Some(&world_n)) = (made.get(&at), made.get(&(at.0, None)))
                {
                    let bodies: Vec<u8> = all.iter().map(|(_, r)| r.body[0]).collect();
                    let own_pos = bodies.iter().position(|&b| b == own_n);
                    let world_pos = bodies.iter().position(|&b| b == world_n);
                    prop_assert!(
                        own_pos == Some(0) && world_pos.is_some_and(|pos| pos > 0),
                        "expected own ({own_n}) before world ({world_n}) in {bodies:?}"
                    );
                }
            }
        }
    }
}
