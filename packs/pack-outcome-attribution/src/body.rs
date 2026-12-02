//! The compiled body of the attribution pack. A body does not write: it answers a batch the Gate applies whole.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration and pin.
#[derive(Clone, Debug)]
pub struct AttributionBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for AttributionBody {
    fn default() -> Self {
        AttributionBody::new()
    }
}

impl AttributionBody {
    pub fn new() -> AttributionBody {
        let declaration = declaration();
        let pin = declaration.pin();
        AttributionBody { declaration, pin }
    }
}

impl CompiledBody for AttributionBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if self.declaration.verbs.iter().any(|verb| &verb.name == name) {
            return Err(Refusal::new(words::NOT_BUILT, format!("{name} is declared and its body is not built yet")));
        }
        Err(no_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_entry(hook))
    }
}

fn no_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the attribution pack"))
}
