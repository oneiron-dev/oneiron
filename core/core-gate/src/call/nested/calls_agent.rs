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
