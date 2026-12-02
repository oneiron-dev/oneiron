//! The pack's compiled body: one entry per verb and job, by name. A body does not write (it answers a batch),
//! judges no permission (the Gate did) and starts nothing.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct PlanBody {
    declaration: Declaration,
}

impl PlanBody {
    pub fn new() -> PlanBody {
        PlanBody { declaration: declaration() }
    }
}

impl Default for PlanBody {
    fn default() -> Self {
        PlanBody::new()
    }
}

impl CompiledBody for PlanBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the work-planning pack has no entry {name} yet")))
    }

    /// The pack declares no hook.
    fn hook(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the work-planning pack has no hook {name}")))
    }
}
