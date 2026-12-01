//! The compiled body.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The body of the commitments pack.
pub struct CommitmentsBody {
    declaration: Declaration,
}

impl CommitmentsBody {
    pub fn new() -> CommitmentsBody {
        CommitmentsBody { declaration: declaration() }
    }
}

impl Default for CommitmentsBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for CommitmentsBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{} is not built yet", name.as_str())))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
