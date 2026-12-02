//! The compiled body of the extract pack. Every entry is called by the Gate with one context, a view and the
//! input's frame, and answers output bytes and a `Batch`.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source.
#[derive(Clone, Debug)]
pub struct ExtractBody {
    declaration: Declaration,
    pin: Pin,
}

impl ExtractBody {
    pub fn new() -> ExtractBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ExtractBody { declaration, pin }
    }
}

impl Default for ExtractBody {
    fn default() -> ExtractBody {
        ExtractBody::new()
    }
}

impl CompiledBody for ExtractBody {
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
    Refusal::new(words::NO_SUCH_ENTRY, format!("the extract pack has no verb, job or hook {name}"))
}
