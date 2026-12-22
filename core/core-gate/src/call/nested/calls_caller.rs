macro_rules! slot_called_by_a_body {
    () => {
        fn called_by_a_body(&self) -> bool {
            matches!(self.header.act.origin, Origin::Nested { .. })
        }
    };
}
pub(super) use slot_called_by_a_body;

macro_rules! slot_calling_pack {
    () => {
        // Need TASKS-CALLER-PACK: proved by the Gate's own call (`FromOuter::by_pack`), never by the input.
        fn calling_pack(&self) -> Option<Name> {
            self.calling.clone()
        }
    };
}
pub(super) use slot_calling_pack;
