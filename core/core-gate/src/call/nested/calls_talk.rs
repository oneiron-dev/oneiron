use super::{CallSource, GateCalls, Id, Place, View};

impl<'g, G: CallSource> GateCalls<'g, G> {
    pub(super) fn conversation_keeper(&self) -> Option<std::cell::Ref<'_, &'g mut G>> {
        if self.stopped.borrow().is_some() {
            return None;
        }
        let gate = self.gate.try_borrow().ok()?;
        let keeper = gate
            .tables()
            .keeper_of(&core_rows::conversation::PORT_CONVERSATION_KEEPER)?;
        (keeper.name == self.pack).then_some(gate)
    }

    pub(super) fn check_member(
        &self,
        room: Id,
        person: Id,
        lookup: fn(&dyn View, &core_people::PeoplePart, Place, Id, Id) -> Option<bool>,
    ) -> bool {
        let Some(gate) = self.conversation_keeper() else {
            return false;
        };
        let people = &gate.folded().people;
        people.is_in(&core_people::PersonId(person))
            && lookup(
                &self.header.memory.act_view().whole(),
                people,
                self.place,
                room,
                person,
            )
            .unwrap_or(false)
    }
}

macro_rules! overrides {
    () => {
        fn wake_pause_current(&self, note: Id) -> bool {
            if !matches!(self.pack.as_str(), "talk" | "tools") {
                return false;
            }
            let view = self.header.memory.act_view();
            let key = RowKey::by_id(core_rows::memory::TABLE_ENTITY, note);
            view.get(&key).is_some()
                && current_control(
                    &view.whole(),
                    self.place,
                    &key,
                    self.header.clock_enrolled,
                    &(self.header.owners)(),
                )
        }

        fn turn_making_model(&self, row: &RowKey) -> Option<String> {
            use core_rows::conversation::TABLE_TURN;
            if row.table != TABLE_TURN {
                return None;
            }
            let _keeper = self.conversation_keeper()?;
            let view = self.header.memory.act_view();
            let stored = view.get(row)?;
            if stored.kind != TABLE_TURN {
                return None;
            }
            model_reads::made_with_of_receipt(&view.whole(), stored.stamp.basis)
                .map(|m| m.answered.unwrap_or(m.model))
        }

        fn room_has_member(&self, room: Id, person: Id) -> bool {
            self.check_member(room, person, crate::call::room_at_place_has_member)
        }

        fn private_thread_has_member(&self, room: Id, person: Id) -> bool {
            self.check_member(
                room,
                person,
                crate::call::private_thread_at_place_has_member,
            )
        }
    };
}
pub(super) use overrides;
