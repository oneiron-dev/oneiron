//! The compiled body of the critic pack.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration and pin.
#[derive(Clone, Debug)]
pub struct CriticBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for CriticBody {
    fn default() -> Self {
        CriticBody::new()
    }
}

impl CriticBody {
    pub fn new() -> CriticBody {
        let declaration = declaration();
        let pin = declaration.pin();
        CriticBody { declaration, pin }
    }
}

impl CompiledBody for CriticBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no hook {hook}")))
    }
}
