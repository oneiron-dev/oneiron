//! The compiled body: one module per group of verbs.

use crate::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The persona pack's body.
pub struct PersonaBody {
    declaration: Declaration,
    pin: Pin,
}

impl PersonaBody {
    pub fn new() -> PersonaBody {
        let declaration = declaration();
        let pin = declaration.pin();
        PersonaBody { declaration, pin }
    }
}

impl Default for PersonaBody {
    fn default() -> PersonaBody {
        PersonaBody::new()
    }
}

impl CompiledBody for PersonaBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if self.declaration.verbs.iter().any(|v| &v.name == name) {
            return Err(Refusal::new(words::NOT_BUILT, format!("{name} is declared and its body is not built yet")));
        }
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the persona pack has no entry {name}")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the persona pack declares no hook {hook}")))
    }
}
