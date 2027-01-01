use super::{
    Caller, ChangeSigner, InForce, KeyTable, ReadAt, SetBy, SettingPlace, Value, clear,
    clear_pin_as, first_commit, id, mark_in_force, move_mark, pin_as, set, value_in_force,
};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Stamp};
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
