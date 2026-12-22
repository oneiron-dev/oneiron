//! Agentdef's content-bearing observation of one authenticated child.
use super::GateCalls;
use crate::call::run_cut::{self, spawn};
use core_base::fingerprint::Id;
use core_base::register::Refusal;

impl GateCalls<'_> {
    pub(super) fn recorded_fork(&self, child: Id) -> Result<Option<Vec<u8>>, Refusal> {
        let act = &self.header.act;
        if self.stopped.borrow().is_some()
            || self.pack != spawn::AGENTDEF_PACK
            || !matches!(act.verb.as_str(), "agentdef.resolve" | "agentdef.save")
        {
            return Err(run_cut::run_narrowed());
        }
        let gate = self
            .gate
            .try_borrow()
            .map_err(|_| run_cut::run_narrowed())?;
        let read = gate.read_state(self.times);
        spawn::verify_active_pack(&read, &self.pack)?;
        let active = self
            .run_cut
            .as_ref()
            .map(|r| run_cut::verify_ref(&read, r))
            .transpose()?;
        let bytes = spawn::forks::context(
            &read,
            self.header.memory.act_view(),
            active.as_ref(),
            act.actor,
            self.place,
            child,
        )?;
        if bytes.is_some() {
            self.read_bytes.set(true);
        }
        Ok(bytes)
    }
}
