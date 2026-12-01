//! The compiled body.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

#[derive(Clone, Debug)]
pub struct HealthBody {
    declaration: Declaration,
    pin: Pin,
}

impl HealthBody {
    pub fn new() -> HealthBody {
        let declaration = declaration();
        let pin = declaration.pin();
        HealthBody { declaration, pin }
    }
}

impl Default for HealthBody {
    fn default() -> Self {
        HealthBody::new()
    }
}

impl CompiledBody for HealthBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(no_such_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the health pack has no entry {name}"))
}
