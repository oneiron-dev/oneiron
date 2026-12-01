//! The compiled body of the agent-definitions pack. Every entry is called by the Gate after it judged the power; it
//! answers output bytes and a `Batch`, and checks no permission.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration, so its kinds and the defaults of its keys come from the one
/// source the core carries the pack by.
#[derive(Clone, Debug)]
pub struct AgentDefinitionsBody {
    declaration: Declaration,
    pin: Pin,
}

impl AgentDefinitionsBody {
    pub fn new() -> AgentDefinitionsBody {
        let declaration = declaration();
        let pin = declaration.pin();
        AgentDefinitionsBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for AgentDefinitionsBody {
    fn default() -> Self {
        AgentDefinitionsBody::new()
    }
}

impl CompiledBody for AgentDefinitionsBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the agent-definitions pack has no entry {name} yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the agent-definitions pack declares no hook {hook}")))
    }
}
