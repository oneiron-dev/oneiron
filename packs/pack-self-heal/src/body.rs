//! The pack's compiled body: one entry per verb and job, by name. A body does not write (it answers a batch), judges
//! no permission (the Gate did) and starts nothing (a cadence is a declared job).

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct HealBody {
    declaration: Declaration,
}

impl HealBody {
    pub fn new() -> HealBody {
        HealBody { declaration: declaration() }
    }
}

impl Default for HealBody {
    fn default() -> Self {
        HealBody::new()
    }
}

impl CompiledBody for HealBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the heal pack has no body for {name} yet")))
    }

    /// The pack declares no hook: `heal.auto_test` waits for G77 (an act that names its ground) and G91.
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
