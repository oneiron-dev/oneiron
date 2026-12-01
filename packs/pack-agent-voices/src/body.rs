//! The body of the agent-voices pack: one entry per verb.

use crate::{PACK, declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct AgentVoicesBody {
    declaration: Declaration,
}

impl AgentVoicesBody {
    pub fn new() -> AgentVoicesBody {
        AgentVoicesBody { declaration: declaration() }
    }
}

impl Default for AgentVoicesBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for AgentVoicesBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
