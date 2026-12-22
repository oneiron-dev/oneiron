macro_rules! slot_work_not_asked_again {
    () => {
        // Need G4: Run's own word for failed work of the CALLING pack that an enqueue would not ask again here.
        fn work_not_asked_again(&self, kind: &Name, key: &[u8]) -> Option<Name> {
            let gate = self.gate.try_borrow().ok()?;
            let here = core_run::Here {
                machine: core_machine::MachineId(gate.machine),
                copy: gate.copy,
                now: self.times.authority,
            };
            core_run::pack_work_not_asked_again(
                &gate.store.snapshot(),
                &here,
                core_run::pack_work_id(&self.pack, kind, key),
            )
        }
    };
}
pub(super) use slot_work_not_asked_again;

macro_rules! slot_run_of_act {
    () => {
        // Need CRIT-RUN-ACTOR: read by the Gate from the work's queued row, never from the input.
        fn run_of_act(&self) -> Option<core_pack_api::ActRun> {
            self.run.clone()
        }
    };
}
pub(super) use slot_run_of_act;
