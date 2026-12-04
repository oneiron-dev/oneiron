//! The body. The names commit: every entry refuses until its piece is built.

use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct FedBody {
    declaration: Declaration,
}

impl FedBody {
    pub fn new() -> FedBody {
        FedBody { declaration: crate::declaration() }
    }
}

impl Default for FedBody {
    fn default() -> FedBody {
        FedBody::new()
    }
}

impl CompiledBody for FedBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the fed pack")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
