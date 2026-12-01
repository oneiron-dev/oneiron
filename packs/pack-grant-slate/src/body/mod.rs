//! The compiled body: one module per group of verbs.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

#[derive(Clone, Debug)]
pub struct SlateBody {
    declaration: Declaration,
    pin: Pin,
}

impl SlateBody {
    pub fn new() -> SlateBody {
        let declaration = declaration();
        let pin = declaration.pin();
        SlateBody { declaration, pin }
    }
}

impl Default for SlateBody {
    fn default() -> Self {
        SlateBody::new()
    }
}

impl CompiledBody for SlateBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(Refusal::new(words::NO_SUCH_ENTRY, name.as_str()))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, hook.as_str()))
    }
}
