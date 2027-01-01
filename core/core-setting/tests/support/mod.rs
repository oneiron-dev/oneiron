use super::{
    Caller, ChangeSigner, CircleRecord, InForce, KeyTable, ReadAt, ReadContext, SetBy,
    SettingPlace, Value, clear, clear_pin_as, first_commit, id, mark_in_force, move_mark, pin_as,
    set, value_in_force,
};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Change, Stamp};
use core_scope::acts::Rosters;
use core_scope::roles::RoomRoles;
use core_scope::room::RoomRoster;
use core_scope::{Actor, ActorKind, ParentChain};
use core_store::{Store, WriteHandle};

pub(super) struct Settings<'a> {
    keys: &'a KeyTable,
    pub(super) store: Store,
    writer: WriteHandle,
}

impl<'a> Settings<'a> {
    pub(super) fn new(keys: &'a KeyTable) -> Self {
        let (store, writer) = Store::open_in_memory();
        let mut settings = Self {
            keys,
            store,
            writer,
        };
        settings.apply(first_commit(keys));
        settings
    }

    pub(super) fn apply(&mut self, batch: Batch) {
        let stamp = Stamp {
            who: id("owner"),
            when: Moment(1),
            basis: id("set"),
            machine: id("machine"),
        };
        self.writer
            .apply(Change::from_batch(batch, &stamp))
            .unwrap();
    }

    pub(super) fn set(&mut self, key: Name, place: SettingPlace, value: Value) {
        self.apply(set(&self.store.snapshot(), self.keys, &key, place, value).unwrap());
    }

    pub(super) fn clear(&mut self, key: Name, place: SettingPlace) {
        self.apply(clear(&self.store.snapshot(), self.keys, &key, place).unwrap());
    }

    pub(super) fn pin(&mut self, key: Name, place: SettingPlace, value: Value) {
        let view = self.store.snapshot();
        self.apply(
            pin_as(
                &view,
                self.keys,
                &key,
                place,
                value,
                ChangeSigner::Owner,
                None,
            )
            .unwrap(),
        );
    }

    pub(super) fn unpin(&mut self, key: Name, place: SettingPlace) {
        let view = self.store.snapshot();
        self.apply(clear_pin_as(&view, self.keys, &key, place, ChangeSigner::Owner, None).unwrap());
    }

    pub(super) fn mark(&mut self, key: Name, mark: SetBy) {
        let owner = Caller {
            is_owner: true,
            owner_grants: &[],
        };
        self.apply(move_mark(&self.store.snapshot(), self.keys, &key, mark, &owner).unwrap());
        assert_eq!(
            mark_in_force(&self.store.snapshot(), self.keys, &key).unwrap(),
            mark
        );
    }

    pub(super) fn read(&self, key: Name, reader: &ReadAt) -> InForce {
        value_in_force(&self.store.snapshot(), self.keys, &key, reader).unwrap()
    }
}

pub(super) fn project(label: &str) -> SettingPlace {
    SettingPlace::Project(id(label))
}

pub(super) fn circle_area(label: &str) -> Place {
    Place {
        project: Axis::One(id(label)),
        ..Place::whole_world(id("world"))
    }
}

pub(super) fn chain(links: &[(u32, &str)]) -> ParentChain {
    ParentChain {
        ancestors: links
            .iter()
            .map(|&(d, label)| (d, circle_area(label)))
            .collect(),
    }
}

pub(super) fn at(links: &[(u32, &str)]) -> ReadAt {
    ReadAt {
        chain: chain(links),
        ..ReadAt::vault()
    }
}

pub(super) fn circle(scope: &mut Rosters, place: Place, who: Id, when: u64) -> SettingPlace {
    let maker = Actor {
        who,
        kind: ActorKind::Human,
    };
    let room = RoomRoster::make_at(place, RoomRoles::shipped(), &maker, Moment(when))
        .unwrap()
        .roster;
    let slot = CircleRecord::of(id("vault"), &room, None).place();
    scope.rooms.insert(room.room(), room);
    slot
}

pub(super) fn circles() -> (Rosters, [SettingPlace; 3]) {
    let mut scope = Rosters::default();
    let places = [("home", 1), ("work", 2), ("work", 3)]
        .map(|(area, when)| circle(&mut scope, circle_area(area), id("owner"), when));
    (scope, places)
}

pub(super) fn circle_context(scope: &Rosters, area: Place) -> ReadContext<'_> {
    ReadContext::new(Some(id("vault")), area, Some(id("owner")), scope)
}

pub(super) fn circle_reader(project: &str) -> ReadAt {
    ReadAt {
        person: Some(id("owner")),
        ..at(&[(0, project)])
    }
}
