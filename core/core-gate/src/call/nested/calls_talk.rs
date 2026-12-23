macro_rules! slot_wake_pause_current {
    () => {
        fn wake_pause_current(&self, note: core_base::fingerprint::Id) -> bool {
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
    };
}
pub(super) use slot_wake_pause_current;

macro_rules! slot_turn_making_model {
    () => {
        fn turn_making_model(&self, row: &RowKey) -> Option<String> {
            use core_rows::conversation::{PORT_CONVERSATION_KEEPER, TABLE_TURN};

            if row.table != TABLE_TURN || self.stopped.borrow().is_some() {
                return None;
            }
            let gate = self.gate.try_borrow().ok()?;
            if !gate
                .tables
                .keeper_of(&PORT_CONVERSATION_KEEPER)
                .is_some_and(|pin| pin.name == self.pack)
            {
                return None;
            }
            let view = self.header.memory.act_view();
            let stored = view.get(row)?;
            if stored.kind != TABLE_TURN {
                return None;
            }
            model_reads::made_with_of_receipt(&view.whole(), stored.stamp.basis)
                .map(|m| m.answered.unwrap_or(m.model))
        }
    };
}
pub(super) use slot_turn_making_model;

macro_rules! slot_room_has_member {
    () => {
        fn room_has_member(
            &self,
            room: core_base::fingerprint::Id,
            person: core_base::fingerprint::Id,
        ) -> bool {
            self.check_room_member(room, person).unwrap_or(false)
        }
    };
}
pub(super) use slot_room_has_member;

macro_rules! slot_private_thread_has_member {
    () => {
        fn private_thread_has_member(
            &self,
            room: core_base::fingerprint::Id,
            person: core_base::fingerprint::Id,
        ) -> bool {
            self.check_private_thread_member(room, person)
                .unwrap_or(false)
        }
    };
}
pub(super) use slot_private_thread_has_member;
