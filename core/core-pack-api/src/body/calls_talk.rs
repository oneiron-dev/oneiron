macro_rules! methods {
    () => {
    /// Talk and tools: is this visible wake-pause note at the act's exact place provably
    /// the last decision, even counting archived or removed notes? No other row,
    /// identity, commit number or reason for uncertainty is returned.
    fn wake_pause_current(&self, _note: Id) -> bool {
        false
    }
    /// Resolves ONLY the model name from the making receipt (`Receipt::made_with`) of a
    /// `conversation.turn` row held by the calling pack and readable through this act's own
    /// narrowed view. Returns `None` for any non-turn row, any calling pack that is not the
    /// installed `memory.conversation_keeper`, any row unseen by the caller, or any turn
    /// whose making receipt has no model attribution (such as a human-authored turn).
    fn turn_making_model(&self, row: &RowKey) -> Option<String> {
        let _ = row;
        None
    }
    /// Checks whether `room` is a standing room at this act's judged place and `person` is an
    /// active enrolled member on its roster (`false` for any calling pack other than the
    /// installed `memory.conversation_keeper`, any room outside this act's place, or any person
    /// not in the vault or not currently on the room's roster).
    fn room_has_member(&self, room: Id, person: Id) -> bool {
        let _ = (room, person);
        false
    }
    /// Checks whether this act's judged place holds one or more private threads that all hang in
    /// `room` (at a place disjoint from `room`'s own place) and `person` is an active enrolled
    /// member in both `room` and every private thread at this place (`false` for any calling pack
    /// other than the installed `memory.conversation_keeper`, at `room`'s own place, when no
    /// private thread sits at this place, or when any roster is missing or corrupt).
    fn private_thread_has_member(&self, room: Id, person: Id) -> bool {
        let _ = (room, person);
        false
    }
    };
}
pub(super) use methods;
