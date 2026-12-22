macro_rules! slot_agent_run {
    () => {
        fn agent_run(&self) -> Option<core_pack_api::body::AgentRun> {
            self.agent_run.clone()
        }
    };
}
pub(super) use slot_agent_run;

macro_rules! slot_child_layout {
    () => {
        fn child_layout(&self) -> Result<Option<core_pack_api::body::ChildLayout>, Refusal> {
            self.board_seed()
        }
    };
}
pub(super) use slot_child_layout;

macro_rules! slot_person_is_live_agent {
    () => {
        fn person_is_live_agent(&self, agent: core_base::fingerprint::Id) -> bool {
            self.check_live_agent(agent).unwrap_or(false)
        }
    };
}
pub(super) use slot_person_is_live_agent;

macro_rules! slot_actor_in_lineage_of {
    () => {
        fn actor_in_lineage_of(&self, person: core_base::fingerprint::Id) -> bool {
            if self.stopped.borrow().is_some() {
                return true;
            }
            if self
                .chain
                .iter()
                .any(|h| h.kind == core_decls::grant::HolderKind::Person && h.id == person)
            {
                return true;
            }
            if self.agent_run.as_ref().is_some_and(|ar| ar.agent == person) {
                return true;
            }
            if let Some(cut_ref) = &self.run_cut {
                let whole = self.header.memory.act_view().whole();
                let Some(rec) = super::run_cut::read_verified_record(&whole, cut_ref) else {
                    return true;
                };
                return rec.in_actor_lineage(person);
            }
            false
        }
    };
}
pub(super) use slot_actor_in_lineage_of;
